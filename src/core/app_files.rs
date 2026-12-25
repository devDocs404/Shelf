//! Keeps what an app, or the person using it, saved in the app's own folder when an update
//! replaces that folder.
//!
//! Each install leaves a list of the files that came with it. At the next update, a file that is
//! not on the list was saved later and moves on to the new version. So does a settings file that
//! came with the app but was changed since, and a link to another place. Everything else comes
//! from the new version.

use super::{
    installer::encode_hex_lower,
    model::InstalledApp,
    storage::{read_json_optional, write_json_atomic},
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

const LIST_NAME: &str = ".shelf-files.json";

/// Files people and apps change. Anything else that came with an app has to match its program.
const SETTINGS: [&str; 15] = [
    "cfg",
    "conf",
    "config",
    "db",
    "ini",
    "json",
    "properties",
    "reg",
    "sqlite",
    "sqlite3",
    "toml",
    "txt",
    "xml",
    "yaml",
    "yml",
];

/// SQLite saves changes in a file next to the database until it merges them in. If the app was
/// cut off before that, the two only work together, and the database alone looks unchanged.
const JOURNALS: [&str; 2] = ["-wal", "-journal"];

/// The files that came with a version, with a checksum for those that hold settings.
type Shipped = BTreeMap<String, Option<String>>;

/// Lists the files of the new version in `payload`, then adds what was saved in the folder it is
/// about to replace. Nothing in the old folder changes, so a failure leaves the app as it was.
pub(super) fn keep_saved_files(
    payload: &Path,
    target_dir: &Path,
    existing: Option<&InstalledApp>,
) -> Result<(), String> {
    let mut shipped = Shipped::new();
    for rel in files_in(payload)? {
        let sum = (is_settings(&rel) && !is_link(&payload.join(&rel)))
            .then(|| checksum(&payload.join(&rel)))
            .transpose()?;
        shipped.insert(list_key(&rel), sum);
    }

    // The apps folder may have been changed in Settings since the last install.
    let old_dir = existing
        .filter(|app| app.install_kind.is_portable() && app.install_dir.is_dir())
        .map_or(target_dir, |app| app.install_dir.as_path());
    if old_dir.is_dir() {
        let before: Option<Shipped> = read_json_optional(&old_dir.join(LIST_NAME)).unwrap_or(None);
        let installed_at = existing.map_or(0, |app| app.installed_at_unix);
        let files: BTreeSet<PathBuf> = files_in(old_dir)?.into_iter().collect();
        for rel in &files {
            if rel == Path::new(LIST_NAME) {
                continue;
            }
            let from = old_dir.join(rel);
            let to = payload.join(rel);
            // A journal goes with its database, and would damage another version of it.
            if let Some(database) = journal_owner(rel)
                && (files.contains(&database) || payload.join(&database).exists())
                && is_journal(&from)?
            {
                continue;
            }
            let mut journals = Vec::new();
            for name in JOURNALS.map(|end| with_ending(rel, end)) {
                if files.contains(&name) && is_journal(&old_dir.join(&name))? {
                    journals.push(name);
                }
            }
            let (came_with_app, changed) = match &before {
                Some(list) => match list.get(&list_key(rel)) {
                    Some(Some(sum)) => (true, *sum != checksum(&from)?),
                    Some(None) => (true, false),
                    None => (false, true),
                },
                // Installed before Shelf kept lists: go by when the file was last written.
                None => {
                    let newer = written_after(&from, installed_at);
                    (!newer, newer)
                }
            };
            let in_use = !journals.is_empty();
            let keep =
                in_use || (changed && (is_settings(rel) || (!came_with_app && !is_there(&to))));
            if !keep {
                continue;
            }
            if in_use {
                for name in JOURNALS.map(|end| payload.join(with_ending(rel, end))) {
                    if is_there(&name) {
                        fs::remove_file(&name)
                            .map_err(|e| format!("Failed removing {}: {e}", name.display()))?;
                    }
                }
            }
            for name in std::iter::once(rel).chain(&journals) {
                let from = old_dir.join(name);
                bring_over(&from, &payload.join(name), old_dir == target_dir)
                    .map_err(|e| format!("Could not keep {}: {e}", from.display()))?;
            }
        }
    }

    write_json_atomic(&payload.join(LIST_NAME), &shipped)
}

/// A link costs no time or space, however much an app has saved. It is only used when the old
/// folder is about to go, so two versions never share a file.
fn bring_over(from: &Path, to: &Path, old_folder_goes: bool) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    if is_there(to) {
        fs::remove_file(to)?;
    }
    if is_link(from) {
        return copy_link(from, to);
    }
    if old_folder_goes && fs::hard_link(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to).map(|_| ())
}

#[cfg(unix)]
fn copy_link(from: &Path, to: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(from)?, to)
}

/// Windows lets everyone make a junction, but not every other kind of link. A junction can only
/// lead to a drive of this computer.
#[cfg(windows)]
fn copy_link(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::{
        fs::{FileTypeExt, symlink_dir, symlink_file},
        process::CommandExt,
    };
    let goal = fs::read_link(from)?;
    if !fs::symlink_metadata(from)?.file_type().is_symlink_dir() {
        return symlink_file(goal, to);
    }
    let name = goal.to_string_lossy();
    let plain = name.strip_prefix(r"\\?\").unwrap_or(&name);
    // Names go in as variables, so that nothing in them is taken for a command.
    let made = plain.as_bytes().get(1..3) == Some(br":\")
        && std::process::Command::new("cmd")
            .raw_arg("/d /v:off /c mklink /J \"%SHELF_LINK%\" \"%SHELF_GOAL%\"")
            .env("SHELF_LINK", to)
            .env("SHELF_GOAL", plain)
            .creation_flags(crate::platform::CREATE_NO_WINDOW)
            .output()?
            .status
            .success();
    if made { Ok(()) } else { symlink_dir(goal, to) }
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// Like `exists`, but also true for a link that leads nowhere.
fn is_there(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn with_ending(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(ending);
    name.into()
}

/// The database a file would belong to if it is a journal.
fn journal_owner(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let owner = JOURNALS.iter().find_map(|end| name.strip_suffix(end))?;
    (!owner.is_empty()).then(|| path.with_file_name(owner))
}

/// Whether a file holds changes SQLite has yet to merge, going by how such files begin.
fn is_journal(path: &Path) -> Result<bool, String> {
    let mut start = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(8).read_to_end(&mut start))
        .map_err(|e| format!("Failed reading {}: {e}", path.display()))?;
    Ok(start.starts_with(&[0x37, 0x7f, 0x06, 0x82])
        || start.starts_with(&[0x37, 0x7f, 0x06, 0x83])
        || start == [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7])
}

fn is_settings(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| SETTINGS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Windows file names ignore case.
fn list_key(rel: &Path) -> String {
    let key = rel.to_string_lossy().replace('\\', "/");
    if cfg!(windows) {
        key.to_lowercase()
    } else {
        key
    }
}

fn written_after(path: &Path, unix: u64) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return true;
    };
    // A file copied in from elsewhere keeps its old change date but gets a new creation date.
    [meta.modified(), meta.created()]
        .into_iter()
        .flatten()
        .filter_map(|time| time.duration_since(UNIX_EPOCH).ok())
        .any(|since| since.as_secs() > unix)
}

fn checksum(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("Failed reading {}: {e}", path.display()))?;
    Ok(encode_hex_lower(&Sha256::digest(&bytes)))
}

/// Every file and link below `root`, without following the links. An unreadable folder is an error, because
/// skipping it would lose what is inside.
fn files_in(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(folder) = folders.pop() {
        let dir = root.join(&folder);
        let failed = |e: std::io::Error| format!("Failed reading {}: {e}", dir.display());
        for entry in fs::read_dir(&dir).map_err(failed)? {
            let entry = entry.map_err(failed)?;
            let path = entry.path();
            let rel = folder.join(entry.file_name());
            if path.is_dir() && !is_link(&path) {
                folders.push(rel);
            } else {
                found.push(rel);
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{installer::atomic_swap_dir, model::InstallKind};
    use tempfile::TempDir;

    fn write(dir: &Path, files: &[(&str, &str)]) {
        for (name, text) in files {
            let path = dir.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }

    fn read(dir: &Path, name: &str) -> Option<String> {
        fs::read_to_string(dir.join(name)).ok()
    }

    fn installed(dir: &Path, at: u64) -> InstalledApp {
        InstalledApp {
            id: "app".into(),
            version: "1.0.0".into(),
            install_kind: InstallKind::PortableZip,
            install_dir: dir.to_path_buf(),
            executable_path: dir.join("app.exe"),
            uninstall_command: None,
            sha256: None,
            shortcuts: Vec::new(),
            installed_at_unix: at,
            name: None,
            author: None,
            repo: None,
            was_community: false,
        }
    }

    /// Installs or updates to a version that ships `files`.
    fn install(
        root: &Path,
        target: &Path,
        existing: Option<&InstalledApp>,
        files: &[(&str, &str)],
    ) {
        let payload = root.join("payload");
        write(&payload, files);
        keep_saved_files(&payload, target, existing).unwrap();
        atomic_swap_dir(&payload, target, "App").unwrap();
    }

    #[test]
    fn updates_keep_saved_files_and_replace_the_rest() {
        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("app");
        let app = installed(&target, 0);
        install(
            tmp.path(),
            &target,
            None,
            &[
                ("app.exe", "v1"),
                ("old.dll", "v1"),
                ("changed.ini", "default 1"),
                ("untouched.ini", "default 1"),
                ("dropped.ini", "default 1"),
                ("readme.md", "v1"),
            ],
        );
        write(
            &target,
            &[
                ("app.exe", "patched"),
                ("changed.ini", "mine"),
                ("saved.dat", "mine"),
                ("profile/deep/history.bin", "mine"),
                ("later.json", "mine"),
                ("plugin.dll", "mine"),
            ],
        );

        // Twice, because what was kept once must be kept again.
        for version in ["v2", "v3"] {
            install(
                tmp.path(),
                &target,
                Some(&app),
                &[
                    ("app.exe", version),
                    ("changed.ini", version),
                    ("untouched.ini", version),
                    ("later.json", version),
                    ("plugin.dll", version),
                    ("readme.md", version),
                ],
            );
            for kept in [
                "changed.ini",
                "saved.dat",
                "profile/deep/history.bin",
                "later.json",
            ] {
                assert_eq!(read(&target, kept).as_deref(), Some("mine"), "{kept}");
            }
            for new in ["app.exe", "untouched.ini", "plugin.dll", "readme.md"] {
                assert_eq!(read(&target, new).as_deref(), Some(version), "{new}");
            }
            for gone in ["old.dll", "dropped.ini"] {
                assert_eq!(read(&target, gone), None, "{gone}");
            }
        }
    }

    #[test]
    fn apps_installed_before_there_were_lists_go_by_date() {
        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("app");
        write(&target, &[("app.exe", "v1"), ("old.dll", "v1")]);
        let now = crate::core::model::unix_now();

        // Everything is older than the install, so nothing was saved since.
        install(
            tmp.path(),
            &target,
            Some(&installed(&target, now + 60)),
            &[("app.exe", "v2")],
        );
        assert_eq!(read(&target, "old.dll"), None);

        // Everything is newer, so what the new version lacks was saved since.
        fs::remove_file(target.join(LIST_NAME)).unwrap();
        write(&target, &[("saved.dat", "mine")]);
        install(
            tmp.path(),
            &target,
            Some(&installed(&target, now - 60)),
            &[("app.exe", "v3")],
        );
        assert_eq!(read(&target, "saved.dat").as_deref(), Some("mine"));
        assert_eq!(read(&target, "app.exe").as_deref(), Some("v3"));
    }

    #[test]
    fn saved_files_follow_an_app_to_a_new_apps_folder() {
        let tmp = TempDir::new().unwrap();
        let old = tmp.path().join("old-place");
        install(tmp.path(), &old, None, &[("app.exe", "v1")]);
        write(&old, &[("saved.ini", "mine")]);

        let new = tmp.path().join("new-place");
        install(
            tmp.path(),
            &new,
            Some(&installed(&old, 0)),
            &[("app.exe", "v2")],
        );
        // A copy, not a link: changing one must not change the other.
        write(&new, &[("saved.ini", "changed")]);
        assert_eq!(read(&old, "saved.ini").as_deref(), Some("mine"));
        assert_eq!(read(&new, "app.exe").as_deref(), Some("v2"));
    }

    #[test]
    fn a_database_and_its_unmerged_changes_stay_together() {
        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("app");
        let v1 = [("app.exe", "v1"), ("data/a.db", "v1"), ("data/b.db", "v1")];
        install(tmp.path(), &target, None, &v1);
        // The app was cut off: its changes to one database are still in the journal only.
        let journal = [0x37, 0x7f, 0x06, 0x82, 0, 1];
        fs::write(target.join("data/a.db-wal"), journal).unwrap();
        write(&target, &[("data/b.db-wal", ""), ("notes-journal", "mine")]);

        let v2 = [("app.exe", "v2"), ("data/a.db", "v2"), ("data/b.db", "v2")];
        let existing = installed(&target, 0);
        install(tmp.path(), &target, Some(&existing), &v2);
        assert_eq!(read(&target, "app.exe").as_deref(), Some("v2"));
        assert_eq!(read(&target, "data/a.db").as_deref(), Some("v1"));
        assert_eq!(fs::read(target.join("data/a.db-wal")).unwrap(), journal);
        assert_eq!(read(&target, "data/b.db").as_deref(), Some("v2"));
        assert_eq!(read(&target, "notes-journal").as_deref(), Some("mine"));

        // Without its database, a journal would only damage the new one.
        fs::remove_file(target.join("data/a.db")).unwrap();
        install(tmp.path(), &target, Some(&existing), &v2);
        assert_eq!(read(&target, "data/a.db").as_deref(), Some("v2"));
        assert!(!target.join("data/a.db-wal").exists());
    }

    #[test]
    fn links_someone_made_in_an_app_folder_are_kept() {
        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("app");
        install(tmp.path(), &target, None, &[("app.exe", "v1")]);
        // Characters that mean something to the command line.
        let elsewhere = tmp.path().join("my saves & 100% ^more");
        write(&elsewhere, &[("save.dat", "mine")]);
        let link = target.join("saves & 50% off");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let made = std::process::Command::new("cmd")
                .raw_arg("/d /v:off /c mklink /J \"%LINK%\" \"%GOAL%\"")
                .env("LINK", &link)
                .env("GOAL", &elsewhere)
                .output()
                .unwrap();
            assert!(made.status.success());
        }

        // Twice, since the first update rewrites the list.
        for version in ["v2", "v3"] {
            let existing = installed(&target, 0);
            install(
                tmp.path(),
                &target,
                Some(&existing),
                &[("app.exe", version)],
            );
            assert!(is_link(&link));
            assert_eq!(read(&link, "save.dat").as_deref(), Some("mine"));
        }
        write(&link, &[("save.dat", "more")]);
        assert_eq!(read(&elsewhere, "save.dat").as_deref(), Some("more"));

        // A place the new version uses itself is not replaced by a link.
        let shipped = [("app.exe", "v4"), ("saves & 50% off/new.dat", "v4")];
        install(tmp.path(), &target, Some(&installed(&target, 0)), &shipped);
        assert!(!is_link(&link));
        assert_eq!(read(&elsewhere, "save.dat").as_deref(), Some("more"));
    }

    #[test]
    fn a_file_that_cannot_be_kept_stops_the_update() {
        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("app");
        install(tmp.path(), &target, None, &[("app.exe", "v1")]);

        // The new version has a file where the folder with the saved file is.
        write(&target, &[("data/saved.bin", "mine")]);
        let payload = tmp.path().join("payload");
        write(&payload, &[("app.exe", "v2"), ("data", "a file now")]);
        assert!(keep_saved_files(&payload, &target, Some(&installed(&target, 0))).is_err());
        assert_eq!(read(&target, "data/saved.bin").as_deref(), Some("mine"));
        assert_eq!(read(&target, "app.exe").as_deref(), Some("v1"));
    }
}
