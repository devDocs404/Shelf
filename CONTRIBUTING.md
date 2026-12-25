# Contributing to Shelf

Thank you for helping grow Shelf and the cross-platform Community App Catalog!

## Personal Apps vs. Community Apps

- **Personal Apps (My Apps):** Add, edit, and remove public or private GitHub repositories directly inside Shelf for Windows, macOS, and Linux. Personal apps stay local to your device, support portable builds and installers, and require no approval.
- **Personal GitHub `shelf.json` Sync:** Export your My Apps from **Settings → Catalog → Export**, push the `shelf.json` to your own GitHub repo or Gist (public or private), and attach its URL in **Settings → Catalog → Personal Shelf Sync** to sync across Windows, macOS, and Linux. Schema: [`catalog/personal-shelf-schema.json`](catalog/personal-shelf-schema.json).
- **Community Apps:** Every Community app follows the same unified standard. Changes to [`catalog/community.json`](catalog/community.json) require maintainer review (`.github/CODEOWNERS` requires `@devDocs404`) and passing CI checks.

## Unified Community App Standard

1. **Public open-source repository:** Public GitHub repository with an SPDX open-source license and `README.md`.
2. **Root `shelf.json` manifest:** Valid `shelf.json` at the repo root matching [`catalog/manifest-schema.json`](catalog/manifest-schema.json). Supports legacy Windows `installer` or cross-platform `platforms` (`windows`, `macos`, `linux`).
3. **Standardized logo:** Square PNG (`128x128` to `512x512`, recommended `256x256`), max `512 KB`, served over `https://`.
4. **Native packages per declared OS:**
   - **Windows:** `nsis_installer` or `msi_installer` (silent install/uninstall + standard Uninstall & App Paths registry keys).
   - **macOS:** `macos_dmg`, `macos_app_zip`, or `macos_pkg`.
   - **Linux:** `linux_appimage`, `linux_tarball`, `linux_deb`, or `linux_rpm`.
5. **Release integrity:** Attach a companion SHA-256 checksum file (`*.sha256` or `*checksums*`) to every release.
6. **Clean copy & no secrets:** Unique lowercase `id` (`a-z`, `0-9`, `-`), concise tagline, and zero tokens, private URLs, or local machine paths.

### Multi-OS `shelf.json` Example

```json
{
  "schema_version": 1,
  "id": "my-app",
  "name": "MyApp",
  "tagline": "Fast native cross-platform utility",
  "category": "Utilities",
  "accent": "#FF385C",
  "icon": "assets/icon.png",
  "homepage": "https://github.com/owner/my-app",
  "platforms": {
    "windows": {
      "asset_patterns": ["*windows*x86_64*setup.exe"],
      "exclude_patterns": ["*arm64*", "*.sha256"],
      "checksum_patterns": ["*.sha256", "*checksums*"],
      "executable": "myapp.exe",
      "install_kind": "nsis_installer",
      "silent_args": ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
    },
    "macos": {
      "asset_patterns": ["*macos*universal*.dmg"],
      "exclude_patterns": ["*.sha256"],
      "checksum_patterns": ["*.sha256", "*checksums*"],
      "executable": "MyApp.app",
      "install_kind": "macos_dmg"
    },
    "linux": {
      "asset_patterns": ["*linux*x86_64*.AppImage"],
      "exclude_patterns": ["*.sha256"],
      "checksum_patterns": ["*.sha256", "*checksums*"],
      "executable": "MyApp.AppImage",
      "install_kind": "linux_appimage"
    }
  }
}
```

## Contributing Code

Before opening a pull request:

```bash
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
python3 scripts/validate-catalog.py
```
