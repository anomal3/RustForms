use std::{cell::RefCell, rc::Rc};

use crate::{
    binding::Converter,
    data::Data,
    host::{Source, XamlWindow},
    window::RunError,
};

/// Общее для всех окон программы.
#[derive(Clone, Default)]
pub(crate) struct AppState {
    pub sources: Vec<Source>,
    pub converters: Vec<(String, Converter)>,
}

thread_local! {
    static STATE: RefCell<AppState> = RefCell::default();
}

pub(crate) fn state() -> AppState {
    STATE.with_borrow(Clone::clone)
}

/// Настройка программы перед показом первого окна.
///
/// ```ignore
/// App::new()
///     .resources(resources!("app.xaml"))
///     .converter("Age", |value, _| format!("{} лет", value.to_text()).into())
///     .run(MainWindow::load())
/// ```
#[derive(Default)]
pub struct App(());

impl App {
    pub fn new() -> Self {
        STATE.with_borrow_mut(|s| *s = AppState::default());
        Self(())
    }

    /// Стили и ресурсы, доступные во всех окнах.
    pub fn resources(self, source: Source) -> Self {
        STATE.with_borrow_mut(|s| s.sources.push(source));
        self
    }

    /// Свой преобразователь для `{Binding …, Converter=Имя}`: значение и `ConverterParameter`.
    pub fn converter(self, name: &str, f: impl Fn(&Data, &str) -> Data + 'static) -> Self {
        STATE.with_borrow_mut(|s| s.converters.push((name.to_owned(), Rc::new(f))));
        self
    }

    /// Добавляет шрифт из файла, вложенного в программу.
    pub fn font(self, data: &'static [u8]) -> Self {
        crate::host::engine().borrow_mut().add_font(data.to_vec());
        self
    }

    /// Показывает окно и работает, пока его не закроют.
    pub fn run<W: XamlWindow>(self, window: W) -> Result<(), RunError> {
        crate::window::run(window)
    }
}
