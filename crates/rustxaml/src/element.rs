//! Ручки элементов: через них код окна меняет то, что на экране.

use std::{cell::RefCell, fmt, ops::Deref, rc::Rc};

use rustxaml_markup::schema::{Prop, p};
use rustxaml_render::{Color, Point};

use crate::{
    tree::{NodeId, Tree},
    value::Value,
};

pub(crate) type Shared = Rc<RefCell<Tree>>;

/// Любой элемент. У именованных в разметке есть свои типы: [`TextBox`], [`Button`]…
#[derive(Clone)]
pub struct Element {
    pub(crate) tree: Option<Shared>,
    pub(crate) id: Option<NodeId>,
}

impl fmt::Debug for Element {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Element({})", self.type_name())
    }
}

impl PartialEq for Element {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Element {
    pub(crate) fn new(tree: &Shared, id: NodeId) -> Self {
        Self { tree: Some(tree.clone()), id: Some(id) }
    }

    /// Ручка, за которой пока ничего нет: элемент ещё не создан или уже удалён.
    pub(crate) fn empty() -> Self {
        Self { tree: None, id: None }
    }

    fn with<R>(&self, f: impl FnOnce(&mut Tree, NodeId) -> R) -> Option<R> {
        let mut tree = self.tree.as_ref()?.borrow_mut();
        let id = self.id.filter(|&id| tree.exists(id))?;
        Some(f(&mut tree, id))
    }

    /// Есть ли ещё такой элемент.
    pub fn exists(&self) -> bool {
        self.with(|_, _| ()).is_some()
    }

    pub fn type_name(&self) -> &'static str {
        self.with(|t, id| t[id].ty.name()).unwrap_or("нет")
    }

    pub(crate) fn read(&self, prop: Prop) -> Value {
        self.with(|t, id| t.get(id, prop)).unwrap_or(Value::Null)
    }

    pub(crate) fn write(&self, prop: Prop, value: Value) {
        self.with(|t, id| t.set(id, prop, value));
    }

    /// Свойство по имени из разметки: `element.get("Width")`.
    pub fn get(&self, name: &str) -> Value {
        self.with(|t, id| {
            let prop = t.context.find_prop(t[id].ty, t[id].user, name)?;
            Some(t.get(id, prop))
        })
        .flatten()
        .unwrap_or(Value::Null)
    }

    /// Меняет свойство по имени; `false` — такого свойства нет.
    pub fn set(&self, name: &str, value: impl Into<Value>) -> bool {
        let value = value.into();
        self.with(|t, id| match t.context.find_prop(t[id].ty, t[id].user, name) {
            Some(prop) => {
                t.set(id, prop, value);
                true
            }
            None => false,
        })
        .unwrap_or(false)
    }

    pub fn width(&self) -> f32 {
        self.with(|t, id| t[id].rect.width).unwrap_or(0.0)
    }

    pub fn height(&self) -> f32 {
        self.with(|t, id| t[id].rect.height).unwrap_or(0.0)
    }

    pub fn set_width(&self, width: f32) {
        self.write(p::Width, width.into());
    }

    pub fn set_height(&self, height: f32) {
        self.write(p::Height, height.into());
    }

    /// Левый верхний угол в координатах окна.
    pub fn window_position(&self) -> Point {
        let rect = self.with(|t, id| t.window_rect(id)).unwrap_or_default();
        Point::new(rect.x, rect.y)
    }

    pub fn is_visible(&self) -> bool {
        self.with(|t, id| t.option(id, p::Visibility) == 0).unwrap_or(false)
    }

    /// Невидимый элемент места не занимает.
    pub fn set_visible(&self, visible: bool) {
        self.write(p::Visibility, Value::Enum(u8::from(!visible)));
    }

    pub fn is_enabled(&self) -> bool {
        self.read(p::IsEnabled).is_true()
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.write(p::IsEnabled, enabled.into());
    }

    pub fn set_opacity(&self, opacity: f32) {
        self.write(p::Opacity, opacity.into());
    }

    pub fn set_background(&self, color: Color) {
        self.write(p::Background, color.into());
    }

    pub fn set_foreground(&self, color: Color) {
        self.write(p::Foreground, color.into());
    }

    pub fn set_font_size(&self, size: f32) {
        self.write(p::FontSize, size.into());
    }

    pub fn set_margin(&self, left: f32, top: f32, right: f32, bottom: f32) {
        self.write(p::Margin, Value::Thickness([left, top, right, bottom]));
    }

    pub fn set_tool_tip(&self, text: &str) {
        self.write(p::ToolTip, text.into());
    }

    pub fn focus(&self) {
        self.with(|t, id| t.focus(id, false));
    }

    pub fn is_focused(&self) -> bool {
        self.with(|t, id| t.input.focus == Some(id)).unwrap_or(false)
    }

    /// Прокручивает внешние области, чтобы элемент стало видно.
    pub fn bring_into_view(&self) {
        self.with(|t, id| t.reveal(id));
    }

    /// Весь текст внутри элемента, через пробел.
    pub fn shown_text(&self) -> String {
        self.with(|t, id| {
            t.subtree(id)
                .into_iter()
                .filter(|&n| t[n].ty == rustxaml_markup::schema::T::TextBlock)
                .map(|n| t.text(n, p::Text).to_string())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
    }

    pub fn parent(&self) -> Option<Element> {
        let parent = self.with(|t, id| t[id].parent).flatten()?;
        Some(Element { tree: self.tree.clone(), id: Some(parent) })
    }
}

macro_rules! handles {
    ($($(#[$doc:meta])* $name:ident { $($method:item)* })*) => {$(
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq)]
        pub struct $name(Element);

        impl Deref for $name {
            type Target = Element;

            fn deref(&self) -> &Element {
                &self.0
            }
        }

        impl From<Element> for $name {
            fn from(element: Element) -> Self {
                Self(element)
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self(Element::empty())
            }
        }

        impl $name { $($method)* }
    )*};
}

handles! {
    /// Элемент без собственных методов: панель, рамка, фигура.
    FrameworkElement {}

    TextBlock {
        pub fn text(&self) -> String { self.read(p::Text).text().to_string() }
        pub fn set_text(&self, text: impl Into<String>) { self.write(p::Text, text.into().into()); }
    }

    /// Любой контрол с `Content`.
    ContentControl {
        /// Текст содержимого.
        pub fn content(&self) -> String {
            self.with(|t, id| t.content_text(id).to_string()).unwrap_or_default()
        }
        pub fn set_content(&self, text: impl Into<String>) { self.write(p::Content, text.into().into()); }
    }

    Button {
        pub fn content(&self) -> String { ContentControl(self.0.clone()).content() }
        pub fn set_content(&self, text: impl Into<String>) { self.write(p::Content, text.into().into()); }
        /// Нажимает кнопку из кода.
        pub fn click(&self) { self.with(|t, id| t.click(id)); }
    }

    /// `CheckBox`, `RadioButton`, `ToggleButton`.
    ToggleButton {
        pub fn is_checked(&self) -> bool { self.read(p::IsChecked).is_true() }
        pub fn set_checked(&self, on: bool) { self.write(p::IsChecked, on.into()); }
        pub fn set_content(&self, text: impl Into<String>) { self.write(p::Content, text.into().into()); }
    }

    ToggleSwitch {
        pub fn is_on(&self) -> bool { self.read(p::IsOn).is_true() }
        pub fn set_on(&self, on: bool) { self.write(p::IsOn, on.into()); }
    }

    TextBox {
        pub fn text(&self) -> String { self.read(p::Text).text().to_string() }
        pub fn set_text(&self, text: impl Into<String>) { self.write(p::Text, text.into().into()); }
        pub fn select_all(&self) { self.with(|t, id| t.select_all(id)); }
        /// Выделенный текст.
        pub fn selected_text(&self) -> String {
            self.with(|t, id| {
                let range = t.edit(id).map(|e| e.selection()).unwrap_or_default();
                t.edited_text(id)[range].to_owned()
            })
            .unwrap_or_default()
        }
        pub fn set_read_only(&self, on: bool) { self.write(p::IsReadOnly, on.into()); }
    }

    PasswordBox {
        pub fn password(&self) -> String { self.read(p::Password).text().to_string() }
        pub fn set_password(&self, text: impl Into<String>) { self.write(p::Password, text.into().into()); }
    }

    /// `Slider`, `ProgressBar`, `ProgressRing`.
    RangeBase {
        pub fn value(&self) -> f32 { self.read(p::Value).number() }
        pub fn set_value(&self, value: f32) { self.write(p::Value, value.into()); }
        pub fn set_minimum(&self, value: f32) { self.write(p::Minimum, value.into()); }
        pub fn set_maximum(&self, value: f32) { self.write(p::Maximum, value.into()); }
        pub fn set_indeterminate(&self, on: bool) { self.write(p::IsIndeterminate, on.into()); }
    }

    /// `ListBox`, `ComboBox`, `ItemsControl`.
    Selector {
        pub fn selected_index(&self) -> Option<usize> {
            let index = self.read(p::SelectedIndex).number();
            (index >= 0.0).then_some(index as usize)
        }
        pub fn set_selected_index(&self, index: Option<usize>) {
            self.write(p::SelectedIndex, index.map_or(-1.0, |i| i as f32).into());
        }
        pub fn count(&self) -> usize { self.with(|t, id| t.item_count(id)).unwrap_or(0) }
        pub fn scroll_into_view(&self, index: usize) {
            self.with(|t, id| t.scroll_to_row(id, index));
        }
    }

    ScrollViewer {
        pub fn offset(&self) -> Point {
            self.with(|t, id| t.scroll(id).map(|s| Point::new(s.x, s.y))).flatten().unwrap_or_default()
        }
        pub fn scroll_to(&self, x: f32, y: f32) {
            let now = self.offset();
            self.with(|t, id| t.scroll_by(id, x - now.x, y - now.y));
        }
    }

    Image {
        /// Путь к файлу PNG или JPEG.
        pub fn set_source(&self, path: impl Into<String>) { self.write(p::Source, path.into().into()); }
        /// Готовая картинка, например разобранная через `Bitmap::decode`.
        pub fn set_bitmap(&self, image: Rc<rustxaml_render::Image>) { self.write(p::Source, image.into()); }
    }
}

impl Element {
    /// Цвет свойства, если это сплошная кисть.
    pub fn color(&self, name: &str) -> Option<Color> {
        match self.get(name) {
            Value::Brush(b) => match &*b {
                rustxaml_markup::value::BrushLiteral::Solid(c) => Some(crate::value::color(*c)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Задаёт свойству сплошной цвет.
    pub fn set_color(&self, name: &str, color: Color) -> bool {
        self.set(name, color)
    }
}
