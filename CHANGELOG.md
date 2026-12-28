# Changelog

## 0.4.0

**New**

- One theme file for all the suite's apps. Shelf takes its colors from `theme.toml` if there is one, and reads it again when you return to the window. Without the file nothing changes. The file belongs in:
  - Windows: `%APPDATA%\devDocs404\suite\theme.toml`
  - macOS: `~/Library/Application Support/devDocs404/suite/theme.toml`
  - Linux: `~/.config/devdocs404/suite/theme.toml`
- **Use suite theme** in Settings → General turns it off

## 0.3.0

Shelf now runs on macOS and Linux as well as Windows, with a new look.

**New**

- macOS app for Apple silicon and Intel, and Linux packages for Ubuntu, Debian, Fedora, openSUSE and Arch, plus an AppImage that updates itself
- New home screen, and a full page for every app with screenshots, a formatted README and live install progress
- Command menu (Ctrl+K), downloads panel, and a Motion setting that follows your system
- System notifications when your apps have updates
- Shelf remembers its window, view and filters

**Better**

- Long lists scroll smoothly, even with hundreds of apps, because only what is near the screen is drawn
- Updating an app keeps the settings and files saved in its folder, and links you made there
- Shelf no longer updates or removes an app while it is running
- Background checks ask GitHub only for what is due, so its hourly limit lasts longer

**Good to know**

- **Updating from 0.2.0 or earlier:** those versions don't offer this update by themselves. Download 0.3.0 from the release page, or open Settings, enter `devDocs404/Shelf` under **Shelf update repository**, save, and press the update button that appears at the bottom of the window. From 0.3.0 on, Shelf finds its own updates.
- The macOS app is not notarized by Apple. The first time, open it, then choose **Open Anyway** in System Settings → Privacy & Security.
- On Linux, Shelf needs a graphics driver with Vulkan support.
- To update the `.deb`, `.rpm` or Arch package, download the new one. The other downloads update themselves from 0.3.0 on.
