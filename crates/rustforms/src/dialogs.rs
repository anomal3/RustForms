//! Системные окна сообщений и выбора файлов. Без окна (тесты) не показываются.

use std::path::PathBuf;

use rustforms_platform::dialogs;
pub use rustforms_platform::dialogs::FileFilter;

use crate::Ui;

impl Ui {
    /// Сообщение с кнопкой «ОК»; возвращается после закрытия.
    pub fn message_box(&mut self, title: &str, text: &str) {
        if let Some(owner) = &self.owner {
            dialogs::message_box(owner, title, text);
        }
    }

    /// Вопрос «Да / Нет».
    pub fn confirm(&mut self, title: &str, text: &str) -> bool {
        self.owner.as_ref().is_some_and(|owner| dialogs::confirm(owner, title, text))
    }

    pub fn open_file(&mut self, filters: &[FileFilter]) -> Option<PathBuf> {
        dialogs::open_file(self.owner.as_ref()?, filters)
    }

    pub fn save_file(&mut self, name: &str, filters: &[FileFilter]) -> Option<PathBuf> {
        dialogs::save_file(self.owner.as_ref()?, name, filters)
    }

    pub fn pick_folder(&mut self) -> Option<PathBuf> {
        dialogs::pick_folder(self.owner.as_ref()?)
    }
}
