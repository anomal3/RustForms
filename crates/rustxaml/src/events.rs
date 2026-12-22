use std::cell::Cell;

use rustxaml_markup::schema::Event;
use rustxaml_render::Point;

use rustforms_platform::input::{Key, Modifiers};

use crate::{element::Element, tree::NodeId, value::Place};

/// Подробности события, общие для всех получателей.
#[derive(Clone, Debug, Default)]
pub(crate) struct Details {
    pub key: Option<Key>,
    pub key_name: String,
    pub modifiers: Modifiers,
    /// В координатах окна.
    pub position: Point,
    pub wheel: f32,
    /// Сообщение страницы или её адрес.
    pub text: String,
}

/// То, что дерево просит сделать хозяина: он один видит структуры пользователя.
#[derive(Debug)]
pub(crate) enum Action {
    Event { event: Event, source: NodeId, details: Details },
    Command { node: NodeId, place: Place },
    OpenUri(String),
}

/// Сведения о событии, которые получает обработчик.
pub struct RoutedArgs {
    pub(crate) sender: Element,
    pub(crate) source: Element,
    pub(crate) details: Details,
    pub(crate) index: Option<usize>,
    pub(crate) handled: Cell<bool>,
    pub(crate) cancelled: Cell<bool>,
}

impl RoutedArgs {
    /// Элемент, в разметке которого записан обработчик.
    pub fn sender(&self) -> &Element {
        &self.sender
    }

    /// Элемент, с которым это случилось: он может быть внутри `sender`.
    pub fn source(&self) -> &Element {
        &self.source
    }

    /// Номер строки списка, внутри которой случилось событие.
    pub fn index(&self) -> Option<usize> {
        self.index
    }

    pub fn key(&self) -> Option<Key> {
        self.details.key
    }

    /// Имя клавиши: `A`, `1`, `F5`, `Enter`.
    pub fn key_name(&self) -> &str {
        &self.details.key_name
    }

    pub fn modifiers(&self) -> Modifiers {
        self.details.modifiers
    }

    /// Мышь относительно `sender`.
    pub fn position(&self) -> Point {
        let at = self.sender.window_position();
        Point::new(self.details.position.x - at.x, self.details.position.y - at.y)
    }

    /// Мышь в координатах окна.
    pub fn window_position(&self) -> Point {
        self.details.position
    }

    /// Текст события: адрес страницы в `NavigationCompleted`, сообщение в `WebMessageReceived`.
    pub fn text(&self) -> &str {
        &self.details.text
    }

    /// Строк прокрутки; вверх — больше нуля.
    pub fn wheel(&self) -> f32 {
        self.details.wheel
    }

    /// Дальше событие не пойдёт.
    pub fn set_handled(&self) {
        self.handled.set(true);
    }

    pub fn is_handled(&self) -> bool {
        self.handled.get()
    }

    /// Для `Closing`: окно останется открытым.
    pub fn cancel(&self) {
        self.cancelled.set(true);
    }
}

/// Идёт ли событие к внешним элементам.
pub(crate) fn bubbles(event: Event) -> bool {
    use Event::*;
    matches!(
        event,
        PreviewPointerPressed
            | PointerPressed
            | PointerReleased
            | PointerMoved
            | PointerWheelChanged
            | Tapped
            | DoubleTapped
            | RightTapped
            | PreviewKeyDown
            | KeyDown
            | KeyUp
            | GotFocus
            | LostFocus
            | Click
            | Checked
            | Unchecked
    )
}
