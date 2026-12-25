//! Cross-platform native desktop notifications (Windows, macOS, Linux).
//!
//! Dispatches notifications asynchronously on a background thread so UI rendering never blocks.

/// Collapses control chars/newlines to single spaces and truncates safely on a char boundary.
pub(crate) fn sanitize_notification_text(raw: &str, max_chars: usize) -> String {
    let cleaned = raw
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>();
    let normalized = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for ch in normalized.chars().take(max_chars) {
        out.push(ch);
    }
    out
}

/// Sends a best-effort native OS desktop notification without blocking the caller.
pub fn send_desktop_notification(title: &str, body: &str) {
    let title = sanitize_notification_text(title, 120);
    let body = sanitize_notification_text(body, 280);
    if title.is_empty() && body.is_empty() {
        return;
    }

    std::thread::spawn(move || {
        send_desktop_notification_sync(&title, &body);
    });
}

#[cfg(target_os = "windows")]
fn send_desktop_notification_sync(title: &str, body: &str) {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x08000000;
    const PS_SCRIPT: &str = r#"
$title = [System.Security.SecurityElement]::Escape($env:SHELF_NOTIF_TITLE)
$body = [System.Security.SecurityElement]::Escape($env:SHELF_NOTIF_BODY)
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] > $null
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument
$xml.LoadXml("<toast><visual><binding template='ToastGeneric'><text>$title</text><text>$body</text></binding></visual></toast>")
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe').Show($toast)
"#;

    let _ = Command::new("powershell.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            PS_SCRIPT,
        ])
        .env("SHELF_NOTIF_TITLE", title)
        .env("SHELF_NOTIF_BODY", body)
        .status();
}

#[cfg(target_os = "macos")]
fn send_desktop_notification_sync(title: &str, body: &str) {
    let _ = std::process::Command::new("osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "display notification (item 2 of argv) with title (item 1 of argv)",
            "-e",
            "end run",
            "--",
            title,
            body,
        ])
        .status();
}

#[cfg(target_os = "linux")]
fn send_desktop_notification_sync(title: &str, body: &str) {
    let _ = std::process::Command::new("notify-send")
        .args(["--app-name=Shelf", "--", title, body])
        .status();
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
fn send_desktop_notification_sync(_title: &str, _body: &str) {}

#[cfg(test)]
mod tests {
    use super::sanitize_notification_text;

    #[test]
    fn sanitize_notification_text_strips_controls_and_respects_char_boundaries() {
        assert_eq!(
            sanitize_notification_text("Shelf\n\tupdate\r\navailable   now", 64),
            "Shelf update available now"
        );
        assert_eq!(sanitize_notification_text("ééééé", 3), "ééé");
        assert_eq!(sanitize_notification_text("  \n\t  ", 20), "");
    }
}
