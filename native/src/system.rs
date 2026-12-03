// the computer's own file pickers and clipboard; the android build has neither yet, so there asking just finds nothing

use std::path::PathBuf;

// a file to open, from the system's picker
#[cfg(not(target_os = "android"))]
pub(crate) async fn pick_file(title: &str, kind: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::AsyncFileDialog::new().set_title(title).add_filter(kind, extensions).pick_file().await.map(|f| f.path().to_path_buf())
}

// the same, for code already off the main thread that can wait on the picker
#[cfg(not(target_os = "android"))]
pub(crate) fn pick_file_now(title: &str, kind: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).add_filter(kind, extensions).pick_file()
}

#[cfg(not(target_os = "android"))]
pub(crate) async fn pick_folder(title: &str) -> Option<PathBuf> {
    rfd::AsyncFileDialog::new().set_title(title).pick_folder().await.map(|f| f.path().to_path_buf())
}

// where to save a new file, suggesting a name
#[cfg(not(target_os = "android"))]
pub(crate) async fn save_file(title: &str, name: &str, kind: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::AsyncFileDialog::new().set_title(title).set_file_name(name).add_filter(kind, extensions).save_file().await.map(|f| f.path().to_path_buf())
}

#[cfg(not(target_os = "android"))]
pub(crate) fn copy_text(text: String) -> bool {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_ok()
}

#[cfg(not(target_os = "android"))]
pub(crate) fn paste_text() -> Option<String> {
    arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok()
}

#[cfg(target_os = "android")]
pub(crate) async fn pick_file(_title: &str, _kind: &str, _extensions: &[&str]) -> Option<PathBuf> {
    None
}

#[cfg(target_os = "android")]
pub(crate) fn pick_file_now(_title: &str, _kind: &str, _extensions: &[&str]) -> Option<PathBuf> {
    None
}

#[cfg(target_os = "android")]
pub(crate) async fn pick_folder(_title: &str) -> Option<PathBuf> {
    None
}

#[cfg(target_os = "android")]
pub(crate) async fn save_file(_title: &str, _name: &str, _kind: &str, _extensions: &[&str]) -> Option<PathBuf> {
    None
}

#[cfg(target_os = "android")]
pub(crate) fn copy_text(_text: String) -> bool {
    false
}

#[cfg(target_os = "android")]
pub(crate) fn paste_text() -> Option<String> {
    None
}
