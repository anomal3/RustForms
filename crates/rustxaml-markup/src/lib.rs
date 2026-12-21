//! Разметка RustXaml: разбор, проверка и описание всех типов.
//!
//! Этим крейтом пользуются движок при запуске, макрос при сборке и подсказки в IDE, поэтому
//! ошибки везде одни и те же.

pub mod complete;
pub mod document;
pub mod schema;
pub mod value;
pub mod xml;

pub use document::{Context, Document, Element, Expr, FileError, Object};
pub use xml::{Error, Pos};
