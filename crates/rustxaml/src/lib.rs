//! RustXaml: окна с разметкой XAML для Windows, Linux, macOS и FossAi.

// Чтобы макросы работали и внутри самого крейта.
extern crate self as rustxaml;

mod app;
mod binding;
mod chart;
mod composite;
mod controls;
pub mod data;
mod date;
mod edit;
mod element;
mod events;
mod grid;
mod host;
mod input;
mod layout;
mod menu;
#[cfg(target_os = "freeos")]
mod message;
mod paint;
mod rich;
pub mod preview;
mod theme;
mod tree;
mod treeview;
mod value;
mod web;
#[cfg(not(target_os = "freeos"))]
mod window;
// FossAi: окна стола FossAi вместо winit — тот же `run`, другой цикл.
#[cfg(target_os = "freeos")]
#[path = "window_fossai.rs"]
mod window;
mod window_handle;

pub use app::App;
pub use data::{Bindable, Data, Described, FromData, Seg};
pub use date::Date;
pub use element::{
    Button, ContentControl, ContentDialog, DataGrid, DatePicker, Element, FrameworkElement, Image, MediaElement, MenuItem, PasswordBox, RangeBase, RichTextBox, ScrollViewer,
    Selector, TextBlock, TextBox, ToggleButton, ToggleSwitch, TreeView, WebView,
};
pub use events::RoutedArgs;
pub use rich::TextFormat;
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
        App, Bindable, Color, Data, Date, Element, Key, Modifiers, Point, Rect, RoutedArgs, Theme,
        ViewModel, Window, commands, resources, xaml,
    };
}
