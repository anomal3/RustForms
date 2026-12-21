//! Макросы RustXaml: проверяют разметку при сборке и связывают её со структурами.

mod markup;
mod model;

use proc_macro::TokenStream;
use syn::{DeriveInput, ItemImpl, ItemStruct, LitStr, parse_macro_input};

/// Связывает структуру с файлом разметки рядом с ней.
///
/// Добавляет поля для всех `x:Name` (в стиле Rust: `NameBox` → `name_box`), поле `window` для
/// окна или `control` для своего контрола и функцию `load()`. Поле `vm` становится данными для
/// привязок. Остальные поля создаются через `Default`.
#[proc_macro_attribute]
pub fn xaml(arguments: TokenStream, item: TokenStream) -> TokenStream {
    let path = parse_macro_input!(arguments as LitStr);
    let item = parse_macro_input!(item as ItemStruct);
    markup::window(&path, item).unwrap_or_else(syn::Error::into_compile_error).into()
}

/// Словарь ресурсов, вложенный в программу.
#[proc_macro]
pub fn resources(input: TokenStream) -> TokenStream {
    let path = parse_macro_input!(input as LitStr);
    markup::resources(&path).unwrap_or_else(syn::Error::into_compile_error).into()
}

/// Делает поля структуры доступными привязкам. `#[vm(skip)]` исключает поле.
///
/// Перечисление без данных привязывается как текст с именем варианта.
#[proc_macro_derive(ViewModel, attributes(vm))]
pub fn view_model(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    model::derive(&input).unwrap_or_else(syn::Error::into_compile_error).into()
}

/// Методы с `&mut self` становятся командами, метод `can_имя(&self) -> bool` говорит, доступна
/// ли команда. Методы с пометкой `#[computed]` читаются привязками как поля.
#[proc_macro_attribute]
pub fn commands(_arguments: TokenStream, item: TokenStream) -> TokenStream {
    let item = parse_macro_input!(item as ItemImpl);
    model::commands(item).unwrap_or_else(syn::Error::into_compile_error).into()
}
