# Contributing to Shelf

Thank you for helping grow Shelf and the Community Windows App Catalog!

## Personal vs. Community Apps

- **Personal / self-hosted apps:** Add, edit, and remove public or private GitHub repositories directly inside Shelf (**Add app**). These stay local to your device and require no approval.
- **Community catalog:** Changes to [`catalog/community.json`](catalog/community.json) are maintainer-approved (`.github/CODEOWNERS` requires `@devDocs404` review plus the `validate` CI check). Use **Submit to Community** or **Suggest edit** in Shelf to open a pre-filled [Community Catalog Submission](.github/ISSUE_TEMPLATE/community-app.yml) issue, or open a pull request.

## Adding an App to the Community Catalog

The built-in Community Catalog lives in [`catalog/community.json`](catalog/community.json) and is validated against [`catalog/schema.json`](catalog/schema.json).

### Requirements for Community Apps

1. **Open source & public**: The app must have a public GitHub repository with compiled Windows release artifacts (`x86_64` `.zip`, `.exe`, or `.msi`) published on GitHub Releases.
2. **Unique lowercase `id`**: Use `a-z`, `0-9`, and hyphens (`-`).
3. **Clean copy**: Use sentence case for `tagline` with no trailing period, no hype words, and no emojis.
4. **Accurate Windows patterns**:
   - Prefer portable archives (`*portable*.zip`, `*windows*x86_64*.zip`) or standalone portable executables over installers when both are offered.
   - Use `exclude_patterns` to filter out `*arm64*`, `*.sig`, `*.sha256`, or non-Windows packages when needed.
   - Set `"executable"` to the main `.exe` filename inside the extracted archive or installed app folder so Shelf can launch and create shortcuts reliably.
   - Include `"checksum_patterns"` (e.g. `["*.sha256", "*checksums*"]`) if the release publishes SHA-256 digests.
5. **No personal secrets or local paths**: Never include tokens, private repository URLs, or machine-specific file paths.

### Example Entry

```json
{
  "id": "my-app",
  "name": "MyApp",
  "accent_split": 2,
  "tagline": "Fast native Windows utility for everyday tasks",
  "author": "owner",
  "category": "Utilities",
  "accent": "#58A6FF",
  "icon_url": "https://raw.githubusercontent.com/owner/my-app/main/assets/icon.png",
  "homepage": "https://github.com/owner/my-app",
  "source": {
    "type": "github_release",
    "repo": "owner/my-app",
    "asset_patterns": ["*windows*x86_64*.zip"],
    "exclude_patterns": ["*arm64*", "*.sha256"],
    "checksum_patterns": ["*.sha256", "*checksums*"],
    "executable": "myapp.exe",
    "install_kind": "auto"
  }
}
```

## Contributing Code

Before opening a pull request:

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
```

Please keep UI updates aligned with Shelf's design principles: matte graphite palette, 4px spacing grid, unified 1.5-stroke line icons, plain-English copy, and zero animations.
