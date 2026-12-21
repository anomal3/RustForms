//! Системные окна сообщений и выбора файлов. `owner` — окно, поверх которого они появятся.

use std::path::PathBuf;

use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use winit::window::Window;

/// Набор расширений в окне выбора файла: `("Текст", &["txt", "md"])`.
pub type FileFilter<'a> = (&'a str, &'a [&'a str]);

fn message(owner: &Window, title: &str, text: &str, buttons: MessageButtons) -> MessageDialogResult {
    MessageDialog::new()
        .set_level(MessageLevel::Info)
        .set_title(title)
        .set_description(text)
        .set_buttons(buttons)
        .set_parent(owner)
        .show()
}

fn files(owner: &Window, filters: &[FileFilter]) -> FileDialog {
    filters
        .iter()
        .fold(FileDialog::new(), |dialog, (name, extensions)| dialog.add_filter(*name, extensions))
        .set_parent(owner)
}

/// Сообщение с кнопкой «ОК»; возвращается после закрытия.
pub fn message_box(owner: &Window, title: &str, text: &str) {
    message(owner, title, text, MessageButtons::Ok);
}

/// Вопрос «Да / Нет».
pub fn confirm(owner: &Window, title: &str, text: &str) -> bool {
    message(owner, title, text, MessageButtons::YesNo) == MessageDialogResult::Yes
}

pub fn open_file(owner: &Window, filters: &[FileFilter]) -> Option<PathBuf> {
    files(owner, filters).pick_file()
}

pub fn save_file(owner: &Window, name: &str, filters: &[FileFilter]) -> Option<PathBuf> {
    files(owner, filters).set_file_name(name).save_file()
}

pub fn pick_folder(owner: &Window) -> Option<PathBuf> {
    files(owner, &[]).pick_folder()
}
