# Contributing to Shelf

Thank you for helping grow Shelf and the Community Windows App Catalog!

## Personal vs. Community Apps

- **Personal Apps (My Apps):** Add, edit, and remove public or private GitHub repositories directly inside Shelf. Personal apps stay local to your device, support both portable builds and setup installers, and require no approval.
  - Removing a Personal App only updates your local Shelf configuration; it never modifies the original repository or the Community catalog.
- **Community Apps:** Every Community app follows the **same single standard** (no separate rules for first-party vs. third-party apps). Changes to [`catalog/community.json`](catalog/community.json) require maintainer review (`.github/CODEOWNERS` requires `@devDocs404`) and passing CI checks.

## Unified Community App Standard

Every app accepted into the Community catalog must meet all of the following requirements:

1. **Public open-source repository:** Public GitHub repository with an SPDX open-source license and `README.md`.
2. **Root `shelf.json` manifest:** Place a valid `shelf.json` at the repository root matching [`catalog/manifest-schema.json`](catalog/manifest-schema.json). Developers choose their own installer filename patterns and silent flags inside `installer`.
3. **Standardized logo:** Square PNG file (`128x128` to `512x512`, recommended `256x256`), maximum `512 KB`, referenced as a repo-relative path in `shelf.json` (recommended: `assets/icon.png`) and served over `https://`.
4. **Windows setup installer & "Open with" registration:** Publish a Windows x64 setup installer (`nsis_installer` or `msi_installer`) on GitHub Releases that:
   - Supports silent install and silent uninstall.
   - Writes standard Windows `Uninstall` registry keys (`DisplayName`, `InstallLocation`, `DisplayIcon`, `QuietUninstallString`).
   - Registers Windows File Explorer **Open with** / `App Paths` directly from the publisher installer (`HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\<exe>` and/or `HKCU\Software\Classes\Applications\<exe>\shell\open\command`). Shelf does not synthesize **Open with** registry entries itself.
5. **Release integrity:** Attach a companion SHA-256 checksum file (`*.sha256` or `*checksums*`) to every release.
6. **Clean copy & no secrets:** Unique lowercase `id` (`a-z`, `0-9`, `-`), sentence-case `tagline` with no trailing period/emojis, and zero tokens, private URLs, or local machine paths.

### Example `shelf.json`

```json
{
  "schema_version": 1,
  "id": "my-app",
  "name": "MyApp",
  "tagline": "Fast native Windows utility for everyday tasks",
  "category": "Utilities",
  "accent": "#58A6FF",
  "icon": "assets/icon.png",
  "homepage": "https://github.com/owner/my-app",
  "installer": {
    "asset_patterns": ["*windows*x86_64*setup.exe"],
    "exclude_patterns": ["*arm64*", "*.sha256"],
    "checksum_patterns": ["*.sha256", "*checksums*"],
    "executable": "myapp.exe",
    "install_kind": "nsis_installer",
    "silent_args": ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
  }
}
```

### Example `catalog/community.json` Entry

```json
{
  "id": "my-app",
  "name": "MyApp",
  "tagline": "Fast native Windows utility for everyday tasks",
  "author": "owner",
  "category": "Utilities",
  "accent": "#58A6FF",
  "icon_url": "https://raw.githubusercontent.com/owner/my-app/HEAD/assets/icon.png",
  "homepage": "https://github.com/owner/my-app",
  "source": {
    "type": "github_release",
    "repo": "owner/my-app",
    "asset_patterns": ["*windows*x86_64*setup.exe"],
    "exclude_patterns": ["*arm64*", "*.sha256"],
    "checksum_patterns": ["*.sha256", "*checksums*"],
    "executable": "myapp.exe",
    "install_kind": "nsis_installer",
    "silent_args": ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
  }
}
```

## Community Workflows

- **Submit or update an app (publishers):** Open a [Community App Submission](.github/ISSUE_TEMPLATE/community-submit.yml) issue or PR. CI validates schema compliance and live release/icon/license checks before `@devDocs404` review.
- **Request an app (users):** Open a lightweight [Request a Community App](.github/ISSUE_TEMPLATE/community-request.yml) issue — no JSON required.
- **Request a takedown (users or publishers):** Open a [Community App Takedown Request](.github/ISSUE_TEMPLATE/community-takedown.yml) issue. Publisher withdrawals require ownership verification from the repo owner/maintainer account.
  - Approved takedowns move the entry into `removed_apps[]` in `catalog/community.json` with `severity: "delisted"` or `"security"`.
  - Synced Shelf clients treat the remote catalog as authoritative so removed apps disappear immediately for new installs.
  - Already-installed apps keep their saved snapshot metadata (`name`, `author`, `repo`, `was_community`) in `state.json` and stop checking for updates: `delisted` apps remain uninstallable or promotable to Personal Apps; `security` removals are flagged for uninstall.

## Contributing Code

Before opening a pull request:

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
python scripts/validate-catalog.py
```

Please keep UI updates aligned with Shelf's design principles: matte graphite palette, 4px spacing grid, unified 1.5-stroke line icons, plain-English copy, and zero animations.
