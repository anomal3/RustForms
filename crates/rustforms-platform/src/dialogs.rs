//! Системные окна сообщений и выбора файлов. `owner` — окно, поверх которого они появятся.

#[cfg(not(target_os = "freeos"))]
use std::path::PathBuf;

#[cfg(not(target_os = "freeos"))]
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
#[cfg(not(target_os = "freeos"))]
use winit::window::Window;

/// Набор расширений в окне выбора файла: `("Текст", &["txt", "md"])`.
pub type FileFilter<'a> = (&'a str, &'a [&'a str]);

/// FossAi: окна выбора файла — системная программа `/bin/filedlg`, модальная к окну
/// `owner` (номер окна стола). Сообщения и вопросы рисует сам RustXaml.
#[cfg(target_os = "freeos")]
pub use fossai_dialogs::*;

#[cfg(target_os = "freeos")]
mod fossai_dialogs {
    use std::path::PathBuf;

    use super::FileFilter;
    use crate::fossai::{FileMode, file_dialog};

    pub fn open_file(owner: i64, filters: &[FileFilter]) -> Option<PathBuf> {
        file_dialog(FileMode::Open, owner, "", filters)
    }

    pub fn save_file(owner: i64, name: &str, filters: &[FileFilter]) -> Option<PathBuf> {
        file_dialog(FileMode::Save, owner, name, filters)
    }

    pub fn pick_folder(owner: i64) -> Option<PathBuf> {
        file_dialog(FileMode::Folder, owner, "", &[])
    }
}

#[cfg(not(target_os = "freeos"))]
fn message(owner: &Window, title: &str, text: &str, buttons: MessageButtons) -> MessageDialogResult {
    MessageDialog::new()
        .set_level(MessageLevel::Info)
        .set_title(title)
        .set_description(text)
        .set_buttons(buttons)
        .set_parent(owner)
        .show()
}

#[cfg(not(target_os = "freeos"))]
fn files(owner: &Window, filters: &[FileFilter]) -> FileDialog {
    filters
        .iter()
        .fold(FileDialog::new(), |dialog, (name, extensions)| dialog.add_filter(*name, extensions))
        .set_parent(owner)
}

#[cfg(not(target_os = "freeos"))]
/// Сообщение с кнопкой «ОК»; возвращается после закрытия.
pub fn message_box(owner: &Window, title: &str, text: &str) {
    message(owner, title, text, MessageButtons::Ok);
}

#[cfg(not(target_os = "freeos"))]
/// Вопрос «Да / Нет».
pub fn confirm(owner: &Window, title: &str, text: &str) -> bool {
    message(owner, title, text, MessageButtons::YesNo) == MessageDialogResult::Yes
}

#[cfg(not(target_os = "freeos"))]
pub fn open_file(owner: &Window, filters: &[FileFilter]) -> Option<PathBuf> {
    files(owner, filters).pick_file()
}

#[cfg(not(target_os = "freeos"))]
pub fn save_file(owner: &Window, name: &str, filters: &[FileFilter]) -> Option<PathBuf> {
    files(owner, filters).set_file_name(name).save_file()
}

#[cfg(not(target_os = "freeos"))]
pub fn pick_folder(owner: &Window) -> Option<PathBuf> {
    files(owner, &[]).pick_folder()
}
