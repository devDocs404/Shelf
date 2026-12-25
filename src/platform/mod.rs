pub mod notifications;
pub use notifications::send_desktop_notification;

#[cfg(windows)]
pub mod windows;

#[cfg(windows)]
pub use windows::*;

/// Validates that `url` is a clean `http://` or `https://` URL safe to pass to the OS handler.
pub fn validate_http_url(url: &str) -> Result<&str, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("URL is empty".into());
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '<' | '>' | '`' | '\\'))
    {
        return Err(format!("Rejected unsafe URL: {trimmed}"));
    }
    let uri = ureq::http::Uri::try_from(trimmed).map_err(|_| format!("Invalid URL: {trimmed}"))?;
    let scheme_ok = uri
        .scheme_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("https") || s.eq_ignore_ascii_case("http"));
    if !scheme_ok {
        return Err("Only http:// and https:// URLs are allowed".into());
    }
    if uri.host().is_none_or(str::is_empty) {
        return Err("URL is missing a host".into());
    }
    if uri.authority().is_some_and(|a| a.as_str().contains('@')) {
        return Err("URL userinfo is not allowed".into());
    }
    Ok(trimmed)
}

#[cfg(not(windows))]
mod stub {
    use std::{collections::BTreeMap, path::Path, path::PathBuf};

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct UninstallEntry {
        pub key_name: String,
        pub display_name: String,
        pub install_location: Option<PathBuf>,
        pub display_icon: Option<PathBuf>,
        pub uninstall_string: Option<String>,
        pub quiet_uninstall_string: Option<String>,
    }

    pub struct SingleInstanceGuard;

    pub fn acquire_single_instance() -> Result<Option<SingleInstanceGuard>, String> {
        Ok(Some(SingleInstanceGuard))
    }

    pub fn wait_for_process_exit(_pid: u32, _timeout: std::time::Duration) {}

    pub fn apply_dark_window_chrome(
        _window: &gpui::Window,
        _light: bool,
        _bg: u32,
        _text: u32,
        _border: u32,
    ) {
    }

    pub fn toggle_window_maximize(_window: &gpui::Window) {}

    pub fn protect_secret(plaintext: &str) -> Result<Vec<u8>, String> {
        Ok(plaintext.as_bytes().to_vec())
    }

    pub fn unprotect_secret(blob: &[u8]) -> Result<String, String> {
        String::from_utf8(blob.to_vec()).map_err(|_| "Invalid UTF-8".into())
    }

    pub fn start_menu_shelf_dir() -> Option<PathBuf> {
        None
    }

    pub fn desktop_dir() -> Option<PathBuf> {
        None
    }

    pub fn create_shortcut(
        _target_exe: &Path,
        _shortcut_path: &Path,
        _description: &str,
    ) -> Result<(), String> {
        Ok(())
    }

    pub fn remove_shortcut(_shortcut_path: &Path) {}

    pub fn snapshot_uninstall_registry() -> BTreeMap<String, UninstallEntry> {
        BTreeMap::new()
    }

    pub fn launch_executable(_exe_path: &Path, _work_dir: &Path) -> Result<u32, String> {
        Err("Launching Windows executables is only supported on Windows".into())
    }

    pub fn open_folder_in_explorer(_path: &Path) -> Result<(), String> {
        Ok(())
    }

    pub fn open_url(url: &str) -> Result<(), String> {
        super::validate_http_url(url)?;
        Ok(())
    }

    pub fn run_silent_command(_cmd: &str) -> Result<(), String> {
        Err("Windows command execution is only supported on Windows".into())
    }
}

#[cfg(not(windows))]
pub use stub::*;

/// Splits a Windows command line (such as a Registry `UninstallString`) into `(executable, args)`.
/// Handles quoted executables, unquoted paths with spaces ending in `.exe`/`.msi`/`.cmd`/`.bat`,
/// and quote-aware argument tokenization (`KEY="value with spaces"`, `\"`).
pub(crate) fn split_command_line(cmd: &str) -> (String, Vec<String>) {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return (String::new(), Vec::new());
    }
    if let Some(rest) = trimmed.strip_prefix('"')
        && let Some(end_quote) = rest.find('"')
    {
        let exe = rest[..end_quote].to_string();
        let tail = rest[end_quote + 1..].trim();
        return (exe, tokenize_windows_args(tail));
    }

    if let Some(split_at) = find_unquoted_exe_end(trimmed) {
        let exe = trimmed[..split_at].trim().to_string();
        let tail = trimmed[split_at..].trim();
        return (exe, tokenize_windows_args(tail));
    }

    if let Some((exe, tail)) = trimmed.split_once(char::is_whitespace) {
        return (exe.to_string(), tokenize_windows_args(tail.trim()));
    }
    (trimmed.to_string(), Vec::new())
}

fn find_unquoted_exe_end(cmd: &str) -> Option<usize> {
    let lower = cmd.to_ascii_lowercase();
    let mut best: Option<usize> = None;
    for ext in [".exe", ".msi", ".cmd", ".bat"] {
        let mut offset = 0;
        while let Some(pos) = lower[offset..].find(ext) {
            let end = offset + pos + ext.len();
            let valid_boundary = cmd[end..].chars().next().is_none_or(char::is_whitespace);
            if valid_boundary {
                best = Some(best.map_or(end, |prev| prev.min(end)));
                break;
            }
            offset = end;
        }
    }
    best
}

fn tokenize_windows_args(tail: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut chars = tail.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let mut arg = String::new();
        let mut in_quotes = false;
        while let Some(ch) = chars.next() {
            match ch {
                '\\' => {
                    let mut backslashes = 1usize;
                    while chars.peek() == Some(&'\\') {
                        chars.next();
                        backslashes += 1;
                    }
                    if chars.peek() == Some(&'"') {
                        for _ in 0..(backslashes / 2) {
                            arg.push('\\');
                        }
                        if backslashes % 2 == 1 {
                            arg.push('"');
                            chars.next();
                        } else {
                            in_quotes = !in_quotes;
                            chars.next();
                        }
                    } else {
                        for _ in 0..backslashes {
                            arg.push('\\');
                        }
                    }
                }
                '"' => {
                    in_quotes = !in_quotes;
                }
                c if c.is_whitespace() && !in_quotes => break,
                c => arg.push(c),
            }
        }
        args.push(arg);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::{split_command_line, validate_http_url};

    #[test]
    fn allows_valid_http_and_https_urls() {
        for url in [
            "https://github.com/devDocs404/Shelf",
            "https://github.com/devDocs404/Shelf#readme",
            "https://example.com/?a=1&b=2#top",
            "http://localhost:8080/docs",
        ] {
            assert_eq!(validate_http_url(url), Ok(url));
        }
    }

    #[test]
    fn rejects_unsafe_or_non_http_urls() {
        for bad in [
            "",
            "   ",
            "file:///C:/Windows/System32/cmd.exe",
            r"\\attacker\share\evil.exe",
            "calc.exe",
            "ms-msdt:/id",
            "javascript:alert(1)",
            "https://example.com/a & calc.exe",
            "https://example.com/\r\ncalc.exe",
            "https://example.com/#\ncalc",
            "https://user@evil.com/path",
            r#"https://example.com/?q=" --arg=calc"#,
            r#"https://example.com/#"calc"#,
            "https:calc.exe",
            "http:foo",
            "https://",
            r"https://github.com\@evil.com",
        ] {
            assert!(validate_http_url(bad).is_err(), "should reject: {bad:?}");
        }
    }

    #[test]
    fn split_command_line_handles_quotes_spaces_and_msi_flags() {
        let (exe, args) = split_command_line(
            r#""C:\Program Files\My App\unins000.exe" /VERYSILENT DIR="C:\My Dir" /LOG="a \"b\"""#,
        );
        assert_eq!(exe, r"C:\Program Files\My App\unins000.exe");
        assert_eq!(args, vec!["/VERYSILENT", r"DIR=C:\My Dir", r#"/LOG=a "b""#]);

        let (exe, args) = split_command_line(r"C:\Program Files\My App\unins000.exe /S");
        assert_eq!(exe, r"C:\Program Files\My App\unins000.exe");
        assert_eq!(args, vec!["/S"]);

        let (exe, args) = split_command_line(r"C:\Program Files\My App\unins000.exe");
        assert_eq!(exe, r"C:\Program Files\My App\unins000.exe");
        assert!(args.is_empty());

        let (exe, args) =
            split_command_line("MsiExec.exe /X{12345678-1234-1234-1234-1234567890AB}");
        assert_eq!(exe, "MsiExec.exe");
        assert_eq!(args, vec!["/X{12345678-1234-1234-1234-1234567890AB}"]);
    }
}
