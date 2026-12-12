//! "Open file location": the file manager shows the executable selected in
//! its folder, through `org.freedesktop.FileManager1.ShowItems` (Minice
//! Files, Dolphin, Nautilus, Nemo all serve it). Without one on the bus the
//! folder opens with `xdg-open`.

use std::path::Path;

/// `file://` URI of an absolute path: every byte outside the unreserved set
/// and `/` is percent-encoded.
pub fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut s = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

/// Shows `path` selected in the file manager. Blocking (D-Bus activation can
/// take a second): call it off the UI thread.
pub fn show(path: &Path) {
    let uri = file_uri(path);
    let shown = zbus::blocking::Connection::session().and_then(|c| {
        c.call_method(
            Some("org.freedesktop.FileManager1"),
            "/org/freedesktop/FileManager1",
            Some("org.freedesktop.FileManager1"),
            "ShowItems",
            &(vec![uri.as_str()], ""),
        )
    });
    if shown.is_err()
        && let Some(dir) = path.parent()
    {
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn().map(|mut c| std::thread::spawn(move || c.wait()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_are_percent_encoded() {
        assert_eq!(file_uri(Path::new("/usr/bin/steam")), "file:///usr/bin/steam");
        assert_eq!(file_uri(Path::new("/opt/My App/app#1")), "file:///opt/My%20App/app%231");
        assert_eq!(file_uri(Path::new("/home/u/Игры")), "file:///home/u/%D0%98%D0%B3%D1%80%D1%8B");
    }
}
