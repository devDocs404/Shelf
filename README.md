<div align="center">

<img src="assets/shelf-256.png" width="96" alt="Shelf icon">

# Shelf

Ultra-light, native Rust Windows app catalog and launcher built with [GPUI](https://www.gpui.rs/). Discover open-source Windows apps from GitHub Releases, track your own personal repositories locally, and install, update, or uninstall them cleanly from a single standalone executable.

</div>

## Features

- **Pure native performance**: Single ~13 MB static executable with hardware-accelerated GPUI rendering and zero WebView overhead.
- **Community Catalog + Local My Apps**: Ships with a PR-curated open-source Windows app catalog ([`catalog/community.json`](catalog/community.json)), while personal or custom `owner/repo` entries added through the UI stay strictly local in **My Apps**.
- **Rich GitHub details**: Fetches stars, forks, license, primary language, topics, release download counts, all detected Windows packages (`.zip`, portable `.exe`, setup `.exe`, `.msi`), release notes, and on-demand README overviews — all cached with GitHub `ETag` (`304 Not Modified`) headers.
- **Safe portable + installer management**: Extracts portable archives safely (Zip-Slip checked), verifies SHA-256 checksums when published, creates optional Start Menu shortcuts, and falls back to silent native installers when needed.
- **Privacy by design**: Zero telemetry. Any optional GitHub personal access token is encrypted at rest using **Windows DPAPI** (`secrets.dpapi`) and is never written to `config.json` or exported bundles.

## Installation (Windows)

- **Setup Installer (recommended)**: Download `Shelf-v<version>-windows-x86_64-setup.exe` from [GitHub Releases](https://github.com/devDocs404/Shelf/releases). It installs Shelf per-user into `%LOCALAPPDATA%\Programs\Shelf` (no admin required) and registers a Start Menu shortcut and `App Paths` entry so Shelf appears in Windows Search and Apps & Features.
- **Portable**: Download `Shelf-windows-x86_64.exe` to run Shelf directly from any folder without installation.

## Data Storage & Privacy

Everything Shelf stores locally lives under `%LOCALAPPDATA%\Shelf` (or a custom directory passed via `--data-dir <path>` or `SHELF_DATA_DIR`):

- `config.json` — Preferences and your local **My Apps** list (never stores tokens).
- `secrets.dpapi` — Optional GitHub token encrypted for your Windows user account via `CryptProtectData`.
- `state.json` — Installed app registry and shortcuts.
- `apps\` — Managed portable applications.
- `cache\` — ETag-cached releases, repo metadata, READMEs, and icons.

## Building from Source (Windows)

Requirements:
- Windows 10/11
- Rust toolchain (`rustc` + `cargo`, edition 2024) with MSVC build tools

```powershell
# Run tests and lints
cargo test
cargo clippy --all-targets -- -D warnings

# Build standalone release binary (statically linked CRT)
cargo build --release

# Package portable executable + Windows setup installer into dist\
powershell -ExecutionPolicy Bypass -File scripts\package.ps1
```

The standalone executable is output to `target\release\shelf.exe`, and packaged release artifacts (including `Shelf-v<version>-windows-x86_64-setup.exe`) are output to `dist\`.

## Contributing

Want to add a great open-source Windows app to the Community Catalog or improve Shelf? See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Licensed under the [MIT License](LICENSE).
