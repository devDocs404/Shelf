<div align="center">

<img src="assets/shelf-256.png" width="96" alt="Shelf icon">

# Shelf

Ultra-light, native Rust cross-platform app catalog and launcher built with [GPUI](https://www.gpui.rs/). Discover open-source apps from GitHub Releases on **Windows, macOS, and Linux**, track personal repositories locally or sync your own cross-platform `shelf.json` from GitHub, and install, update, or uninstall cleanly.

</div>

## Features

- **Pure native performance**: Hardware-accelerated GPUI rendering with zero WebView overhead on Windows, macOS (Universal), and Linux.
- **Community Catalog + Personal My Apps**: Ships with a PR-curated open-source catalog ([`catalog/community.json`](catalog/community.json)) filtered automatically to your OS, while personal `owner/repo` entries stay private in **My Apps**.
- **Personal GitHub `shelf.json` Sync**: Attach a GitHub repo, blob URL, raw URL, or Gist containing your own `shelf.json` in **Settings → Catalog** to keep your My Apps synced across Windows, macOS, and Linux (supports private repos with your token).
- **Rich GitHub details & safe installs**: Stars, forks, license, topics, release notes, formatted README with screenshots, ETag (`304`) caching, Zip/Tar-Slip checks, SHA-256 checksum verification, and native installers (`.exe`/`.msi`, `.dmg`/`.app`/`.pkg`, `.AppImage`/`.tar.*`/`.deb`/`.rpm`).
- **Privacy by design**: Zero telemetry. Optional GitHub tokens are stored via **Windows DPAPI** (`secrets.dpapi`), **macOS Keychain**, or **Linux Secret Service** (with `0600` local fallback when no keyring daemon is available).

## Installation

Download the latest artifacts from [GitHub Releases](https://github.com/devDocs404/Shelf/releases):

- **Windows**: `Shelf-v<version>-windows-x86_64-setup.exe` (recommended per-user installer) or standalone `Shelf-windows-x86_64.exe`.
- **macOS (Universal arm64 + x86_64)**: `Shelf-v<version>-macos-universal.dmg` (drag `Shelf.app` to Applications) or `Shelf-macos-universal.tar.gz`.
- **Linux (`x86_64`)**, with a Vulkan graphics driver:

  | System | File | Install with |
  | --- | --- | --- |
  | Ubuntu 22.04+, Debian 12+ | `.deb` | `sudo apt install ./Shelf-v*.deb` |
  | Fedora | `.rpm` | `sudo dnf install ./Shelf-v*.rpm` |
  | openSUSE | `.rpm` | `sudo zypper install --allow-unsigned-rpm ./Shelf-v*.rpm` |
  | Arch, Manjaro | `.pkg.tar.zst` | `sudo pacman -U ./Shelf-v*.pkg.tar.zst` |
  | Any other | `.AppImage` (updates itself) or `Shelf-linux-x86_64.tar.gz` | `chmod +x`, then open it |

The macOS app is not notarized by Apple. The first time, open it, then choose **Open Anyway** in System Settings → Privacy & Security.

## Data Storage & Privacy

Pass `--data-dir <path>` or set `SHELF_DATA_DIR` to override the default OS data directory:

- **Windows**: `%LOCALAPPDATA%\Shelf`
- **macOS**: `~/Library/Application Support/Shelf`
- **Linux**: `$XDG_DATA_HOME/Shelf` (usually `~/.local/share/Shelf`)

Contents: `config.json` (preferences & local My Apps, never tokens), `state.json` (installed apps & shortcuts), `apps/` (managed portable apps), `cache/` (ETag-cached releases, repos, READMEs, icons, screenshots, and synced personal `shelf.json`).

## Building from Source

Requirements: Rust toolchain (`rustc` + `cargo`, edition 2024).

- **Windows**: MSVC build tools.
- **macOS**: Xcode Command Line Tools (`xcode-select --install`).
- **Linux (Ubuntu/Debian)**:
  ```bash
  sudo apt-get install -y libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev \
    libvulkan-dev libwayland-dev libfontconfig1-dev libdbus-1-dev pkg-config
  ```

```bash
# Run tests and lints
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings

# Package release artifacts
# Windows:
powershell -ExecutionPolicy Bypass -File scripts\package.ps1
# macOS (Universal DMG + tar.gz):
bash scripts/package-macos.sh --universal
# Linux (AppImage + deb + rpm + tar.gz):
bash scripts/package-linux.sh
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for cross-platform `shelf.json` manifest standards, Community submissions, and Personal Sync formats.

## License

Licensed under the [MIT License](LICENSE).
