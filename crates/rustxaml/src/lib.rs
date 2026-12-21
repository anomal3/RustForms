//! RustXaml: окна с разметкой XAML для Windows, Linux и macOS.

// Чтобы макросы работали и внутри самого крейта.
extern crate self as rustxaml;

mod app;
mod binding;
mod controls;
pub mod data;
mod edit;
mod element;
mod events;
mod host;
mod input;
mod layout;
mod paint;
pub mod preview;
mod theme;
mod tree;
mod value;
mod window;
mod window_handle;

pub use app::App;
pub use data::{Bindable, Data, Described, FromData, Seg};
pub use element::{
    Button, ContentControl, Element, FrameworkElement, Image, PasswordBox, RangeBase, ScrollViewer,
    Selector, TextBlock, TextBox, ToggleButton, ToggleSwitch,
};
pub use events::RoutedArgs;
#[doc(hidden)]
pub use host::open;
pub use host::{Component, Host, Names, Source, XamlWindow};
/// Вкладывает словарь ресурсов в программу: `App::new().resources(resources!("app.xaml"))`.
pub use rustxaml_macros::resources;
/// Поля структуры становятся доступны привязкам.
pub use rustxaml_macros::ViewModel;
/// Методы модели становятся командами: `Command="{Binding Save}"`.
pub use rustxaml_macros::commands;
/// Связывает структуру с файлом разметки.
pub use rustxaml_macros::xaml;
pub use rustforms_platform::{
    dialogs::FileFilter,
    input::{Key, Modifiers},
};
pub use rustxaml_render::{Backend, Bitmap, Color, Image as ImageData, Point, Rect};
pub use value::Value;
pub use window::{RunError, run};
pub use window_handle::{Dispatcher, Theme, TimerId, Window};

/// Всё, что обычно нужно окну.
pub mod prelude {
    pub use crate::{
        App, Bindable, Color, Data, Element, Key, Modifiers, Point, Rect, RoutedArgs, Theme,
        ViewModel, Window, commands, resources, xaml,
    };
}
