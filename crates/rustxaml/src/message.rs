//! Сообщение и вопрос «Да / Нет» там, где у системы нет своего окна (FossAi).

use crate::prelude::*;

#[derive(Default, ViewModel)]
pub(crate) struct MessageModel {
    pub text: String,
    pub yes_no: bool,
}

#[xaml("message.xaml")]
pub(crate) struct MessageWindow {
    pub vm: MessageModel,
}

impl MessageWindow {
    fn yes(&mut self, _: &RoutedArgs) {
        self.window.accept();
    }

    fn no(&mut self, _: &RoutedArgs) {
        self.window.close();
    }

    fn key(&mut self, e: &RoutedArgs) {
        match e.key() {
            Some(Key::Enter) => self.window.accept(),
            Some(Key::Escape) => self.window.close(),
            _ => {}
        }
    }
}
