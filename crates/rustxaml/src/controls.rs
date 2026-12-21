//! Поведение контролов: содержимое, списки, выбор, всплывающие части.

use std::rc::Rc;

use rustxaml_markup::{
    schema::{Event, Prop, T, p},
    value::{Binding, Seg, snake},
};
use rustxaml_render::{Image, Path, Rect, TextLayout, TextStyle};

use crate::{
    binding::{Bind, BindTarget},
    data::Data,
    edit::Edit,
    events::{Action, Details},
    tree::{Level, NodeId, Scope, Tree},
    value::{Place, Value},
};

/// Прокрутка.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scroll {
    pub x: f32,
    pub y: f32,
    pub extent: (f32, f32),
    pub viewport: (f32, f32),
    /// Нужны ли полосы.
    pub bars: (bool, bool),
    /// Полоса под мышью или в руке: рисуется шире.
    pub active: bool,
    /// Где схвачена полоса: вертикальная ли, начало мыши и прокрутки.
    pub drag: Option<(bool, f32, f32)>,
}

/// Строки списка внутри `ItemsPresenter`.
#[derive(Debug, Default)]
pub(crate) struct Rows {
    /// Созданные строки по порядку номеров.
    pub made: Vec<(usize, NodeId)>,
    /// Высоты; у ещё не показанных — NaN.
    pub heights: Vec<f32>,
    /// Панель из `ItemsPanel`.
    pub panel: Option<NodeId>,
}

#[derive(Debug, Default)]
pub(crate) enum State {
    #[default]
    None,
    Text {
        layout: Option<Rc<TextLayout>>,
        /// Для чего он разложен.
        key: Option<(Rc<str>, TextStyle, Option<f32>)>,
    },
    Edit(Box<Edit>),
    Scroll(Scroll),
    Rows(Rows),
    /// Строки, написанные в разметке.
    Items(Vec<NodeId>),
    Image(Option<(Rc<str>, Option<Rc<Image>>)>),
    Path(Option<(Rc<str>, Option<Rc<Path>>)>),
}

impl State {
    pub fn for_type(ty: T) -> Self {
        match ty {
            T::TextBlock => State::Text { layout: None, key: None },
            T::TextBox | T::PasswordBox => State::Edit(Box::default()),
            T::ScrollViewer => State::Scroll(Scroll::default()),
            T::ItemsPresenter => State::Rows(Rows::default()),
            T::ItemsControl | T::ListBox | T::ComboBox => State::Items(Vec::new()),
            T::Image => State::Image(None),
            T::Path => State::Path(None),
            _ => State::None,
        }
    }

    /// Элементы, которые хранятся только здесь.
    pub fn owned(&self) -> Vec<NodeId> {
        match self {
            State::Items(items) => items.clone(),
            _ => Vec::new(),
        }
    }
}

impl Tree {
    pub fn emit(&mut self, event: Event, source: NodeId, details: Details) {
        self.queue.push_back(Action::Event { event, source, details });
    }

    fn notify(&mut self, event: Event, source: NodeId) {
        if self.loading == 0 {
            self.emit(event, source, Details::default());
        }
    }

    pub fn has_template(&self, id: NodeId) -> bool {
        self[id].ty.is(T::Control) && matches!(self.get(id, p::Template), Value::Template(_))
    }

    /// Показывает ли элемент `Content` сам, без шаблона.
    fn presents(&self, id: NodeId) -> bool {
        let ty = self[id].ty;
        ty == T::ContentPresenter || (ty.is(T::ContentControl) && !self.has_template(id))
    }

    /// Рисует ли элемент сам фон, рамку и отступ.
    pub fn is_box(&self, id: NodeId) -> bool {
        let ty = self[id].ty;
        ty == T::Border
            || ty == T::ContentPresenter
            || ty.is(T::Panel)
            || (ty.is(T::Control) && !self.has_template(id))
    }

    pub fn scroll(&self, id: NodeId) -> Option<&Scroll> {
        match &self.node(id)?.state {
            State::Scroll(s) => Some(s),
            _ => None,
        }
    }

    pub fn scroll_mut(&mut self, id: NodeId) -> Option<&mut Scroll> {
        match &mut self[id].state {
            State::Scroll(s) => Some(s),
            _ => None,
        }
    }

    pub fn edit(&self, id: NodeId) -> Option<&Edit> {
        match &self.node(id)?.state {
            State::Edit(e) => Some(e),
            _ => None,
        }
    }

    pub fn edit_mut(&mut self, id: NodeId) -> Option<&mut Edit> {
        match &mut self[id].state {
            State::Edit(e) => Some(e),
            _ => None,
        }
    }

    pub fn rows(&self, id: NodeId) -> Option<&Rows> {
        match &self.node(id)?.state {
            State::Rows(r) => Some(r),
            _ => None,
        }
    }

    pub fn rows_mut(&mut self, id: NodeId) -> &mut Rows {
        match &mut self[id].state {
            State::Rows(r) => r,
            _ => unreachable!("строки бывают только у ItemsPresenter"),
        }
    }

    /// Первое построение после создания.
    pub(crate) fn build(&mut self, id: NodeId) {
        let ty = self[id].ty;
        if ty == T::ContentPresenter
            && let Some(owner) = self[id].scope.templated
            && self.exists(owner)
            && self[owner].ty.is(T::ContentControl)
            && self[id].scope.level == Level::Template
            && !self.is_set(id, p::Content)
        {
            // Место для содержимого в шаблоне берёт его у контрола само.
            self.put(id, p::Content, Level::Theme, Value::Link(p::Content), None);
            if !self.is_set(id, p::ContentTemplate) {
                self.put(id, p::ContentTemplate, Level::Theme, Value::Link(p::ContentTemplate), None);
            }
        }
        if let Value::Template(template) = self.get(id, p::Template)
            && ty.is(T::Control)
        {
            self.apply_template(id, &template);
        }
        if self.presents(id) {
            self.refresh_presenter(id);
        }
        match ty {
            T::Border | T::Popup => {
                if let Value::Node(child) = self.get(id, p::Child)
                    && !self[id].children.contains(&child)
                {
                    self[id].children.push(child);
                }
            }
            _ => {}
        }
        match ty {
            T::TextBox | T::PasswordBox => self.text_replaced(id),
            T::ItemsPresenter => self.layout_dirty = true,
            _ => {}
        }
        if ty.is(T::Selector) {
            self.selection_changed(id);
        }
        if ty.is(T::RangeBase) {
            self.coerce(id);
        }
        if ty == T::Popup && self.flag(id, p::IsOpen) {
            self.popups.push(id);
        }
    }

    /// Реакция на изменение свойства готового элемента.
    pub(crate) fn behave(&mut self, id: NodeId, prop: Prop, old: &Value, new: &Value) {
        let ty = self[id].ty;
        match prop {
            p::Content | p::ContentTemplate if self.presents(id) => self.refresh_presenter(id),
            p::Child => {
                if let Value::Node(old) = old {
                    self[id].children.retain(|n| n != old);
                    self.destroy(*old);
                }
                if let Value::Node(new) = *new {
                    self[new].parent = Some(id);
                    self[id].children.push(new);
                }
            }
            p::Template if ty.is(T::Control) => self.rebuild(id, false),
            p::Style => self.rebuild(id, true),
            p::Resources => self.refresh_resources(),
            p::Text if ty == T::TextBox => {
                self.text_replaced(id);
                self.notify(Event::TextChanged, id);
            }
            p::Password if ty == T::PasswordBox => {
                self.text_replaced(id);
                self.notify(Event::PasswordChanged, id);
            }
            p::IsChecked => {
                let on = new.is_true();
                if on && ty == T::RadioButton {
                    self.uncheck_others(id);
                }
                self.notify(if on { Event::Checked } else { Event::Unchecked }, id);
            }
            p::IsOn => self.notify(Event::Toggled, id),
            p::Value => {
                self.coerce(id);
                self.notify(Event::ValueChanged, id);
            }
            p::Minimum | p::Maximum => self.coerce(id),
            p::SelectedIndex => {
                self.selection_changed(id);
                self.notify(Event::SelectionChanged, id);
            }
            p::IsSelected => {
                if new.is_true()
                    && let Some((owner, index)) = self.row_of(id)
                    && self.number(owner, p::SelectedIndex) != index as f32
                {
                    self.set(owner, p::SelectedIndex, index as f32);
                }
            }
            p::ItemsSource | p::DisplayMemberPath | p::ItemTemplate | p::ItemsPanel => {
                self.items_changed(id, old, new, prop);
            }
            p::IsDropDownOpen => {
                self.notify(if new.is_true() { Event::DropDownOpened } else { Event::DropDownClosed }, id);
            }
            p::IsOpen if ty == T::Popup => {
                self.popups.retain(|n| *n != id);
                if new.is_true() {
                    self.popups.push(id);
                }
                self.layout_dirty = true;
            }
            p::RequestedTheme => self.input.theme_changed = true,
            _ => {}
        }
    }

    /// Строит контрол заново: сменился шаблон или стиль.
    fn rebuild(&mut self, id: NodeId, style: bool) {
        self.loading += 1;
        self[id].ready_off();
        // Содержимое принадлежит контролу и переживает смену шаблона.
        for node in self[id].held() {
            if let Some(parent) = self.node(node).and_then(|n| n.parent) {
                self[parent].children.retain(|n| *n != node);
                self[node].parent = Some(id);
            }
        }
        self.drop_template(id);
        if style {
            self.apply_styles(id);
        }
        self[id].ready_on();
        self.build(id);
        self.loading -= 1;
    }

    /// Показывает `Content`: элемент, текст или данные по шаблону.
    fn refresh_presenter(&mut self, id: NodeId) {
        let content = self.get(id, p::Content);
        let template = match self.get(id, p::ContentTemplate) {
            Value::Template(t) => Some(t),
            _ => None,
        };
        // Если меняется только текст, существующий TextBlock остаётся.
        let single = self[id].children.first().copied().filter(|&c| self[c].generated);
        if let Some(child) = single
            && template.is_none()
            && self[child].ty == T::TextBlock
            && !matches!(content, Value::Node(_))
            && !content.is_null()
        {
            self.put(child, p::Text, Level::Local, Value::Text(content.text()), None);
            return;
        }
        if let Some(child) = single
            && template.is_some()
            && let Value::Data(data) = &content
            && self[child].context.as_deref() == Some(&data.0)
        {
            return; // те же данные: изменения принесут привязки внутри
        }
        for child in std::mem::take(&mut self[id].children) {
            if self[child].generated {
                self.destroy(child);
            } else {
                self[child].parent = None;
            }
        }
        let scope = Scope { level: Level::Local, ..self[id].scope };
        match (&content, template) {
            (Value::Node(node), _) => {
                if !self.exists(*node) {
                    return;
                }
                // Элемент уходит с прежнего места.
                if let Some(parent) = self[*node].parent
                    && self.exists(parent)
                {
                    self[parent].children.retain(|n| n != node);
                }
                self[*node].parent = Some(id);
                self[id].children.push(*node);
            }
            (content, Some(template)) if !content.is_null() => {
                let scope = Scope { templated: Some(id), level: Level::Template, ..scope };
                self.loading += 1;
                let before = self[id].context.clone();
                if let Value::Data(data) = content {
                    self[id].context = Some(Rc::new(data.0.clone()));
                }
                let child = self.instantiate(&template.root, Some(id), scope);
                if let Value::Data(data) = content {
                    self[child].context.get_or_insert_with(|| Rc::new(data.0.clone()));
                }
                self[id].context = before;
                self[child].generated = true;
                self[id].children.push(child);
                if !template.triggers.is_empty() {
                    self.apply_data_triggers(id, &template);
                }
                self.loading -= 1;
            }
            (content, None) if !content.is_null() => {
                self.loading += 1;
                let child = self.create(T::TextBlock, Some(id), scope);
                self[child].generated = true;
                self.put(child, p::Text, Level::Local, Value::Text(content.text()), None);
                self.finish(child);
                self[id].children.push(child);
                self.loading -= 1;
            }
            _ => {}
        }
        self.layout_dirty = true;
    }

    /// Значение в пределах Minimum и Maximum.
    fn coerce(&mut self, id: NodeId) {
        let (min, max) = (self.number(id, p::Minimum), self.number(id, p::Maximum));
        let value = self.number(id, p::Value);
        let fixed = value.max(min).min(max.max(min));
        if fixed != value && value.is_finite() {
            self.set(id, p::Value, fixed);
        }
    }

    fn uncheck_others(&mut self, id: NodeId) {
        let group = self.text(id, p::GroupName);
        let candidates = if group.is_empty() {
            self[id].parent.map(|parent| self[parent].children.clone()).unwrap_or_default()
        } else {
            self.root.map(|root| self.subtree(root)).unwrap_or_default()
        };
        for other in candidates {
            if other != id
                && self[other].ty == T::RadioButton
                && self.text(other, p::GroupName) == group
                && self.flag(other, p::IsChecked)
            {
                self.set(other, p::IsChecked, false);
            }
        }
    }

    // ---- списки ----

    /// Дети из разметки: у панели они сразу на месте, у списка станут строками.
    pub(crate) fn adopt_children(&mut self, id: NodeId, created: Vec<NodeId>) {
        if let State::Items(items) = &mut self[id].state {
            *items = created;
        } else {
            self[id].children = created;
        }
    }

    pub fn item_count(&self, owner: NodeId) -> usize {
        match self.get(owner, p::ItemsSource) {
            Value::Data(data) => match data.1 {
                Data::List(len) => len,
                _ => 0,
            },
            _ => match &self[owner].state {
                State::Items(items) => items.len(),
                _ => 0,
            },
        }
    }

    /// Место данных строки вместе с `DisplayMemberPath`.
    fn item_place(&self, owner: NodeId, index: usize, member: bool) -> Option<Place> {
        let Value::Data(data) = self.get(owner, p::ItemsSource) else { return None };
        let mut place = data.0.clone();
        place.path.push(Seg::Index(index));
        if member {
            let name = self.text(owner, p::DisplayMemberPath);
            place.path.extend(name.split('.').filter(|n| !n.is_empty()).map(|n| Seg::Field(snake(n).into())));
        }
        Some(place)
    }

    fn items_changed(&mut self, id: NodeId, old: &Value, new: &Value, prop: Prop) {
        let same_list = |a: &Value, b: &Value| {
            matches!((a, b), (Value::Data(a), Value::Data(b)) if a.0 == b.0)
        };
        let count = self.item_count(id);
        let presenters: Vec<NodeId> =
            self.subtree(id).into_iter().filter(|&n| self[n].ty == T::ItemsPresenter && self[n].scope.templated == Some(id)).collect();
        for presenter in presenters {
            if prop == p::ItemsSource && same_list(old, new) {
                // Тот же список другой длины: лишние строки убираются, остальные обновят привязки.
                let rows = self.rows_mut(presenter);
                rows.heights.resize(count, f32::NAN);
                let extra: Vec<NodeId> =
                    rows.made.iter().filter(|r| r.0 >= count).map(|r| r.1).collect();
                rows.made.retain(|r| r.0 < count);
                for row in extra {
                    self.remove_row(presenter, row);
                }
            } else {
                self.drop_rows(presenter);
            }
        }
        if prop == p::ItemsSource && self[id].ty.is(T::Selector) {
            let selected = self.number(id, p::SelectedIndex);
            if selected >= count as f32 && count > 0 && !self.from_model {
                self.set(id, p::SelectedIndex, -1.0);
            }
            self.selection_changed(id);
        }
        self.layout_dirty = true;
    }

    fn remove_row(&mut self, presenter: NodeId, row: NodeId) {
        let host = self.rows(presenter).and_then(|r| r.panel).unwrap_or(presenter);
        self[host].children.retain(|n| *n != row);
        let owner = self[presenter].scope.templated;
        let kept = owner.is_some_and(|o| matches!(&self[o].state, State::Items(i) if i.contains(&row)));
        if kept {
            self[row].parent = owner;
        } else {
            self.destroy(row);
        }
    }

    pub(crate) fn drop_rows(&mut self, presenter: NodeId) {
        let rows = std::mem::take(self.rows_mut(presenter));
        self.rows_mut(presenter).panel = rows.panel;
        for (_, row) in rows.made {
            self.remove_row(presenter, row);
        }
        self.rows_mut(presenter).panel = None;
        for child in std::mem::take(&mut self[presenter].children) {
            self.destroy(child);
        }
    }

    /// Создаёт строку списка.
    pub(crate) fn make_row(&mut self, owner: NodeId, host: NodeId, index: usize) -> NodeId {
        let row_type = match self[owner].ty {
            T::ListBox => T::ListBoxItem,
            T::ComboBox => T::ComboBoxItem,
            _ => T::ContentPresenter,
        };
        let scope = Scope { level: Level::Local, ..self[owner].scope };
        let from_model = self.item_place(owner, index, false);
        if from_model.is_none() {
            let State::Items(items) = &self[owner].state else { unreachable!("проверено в item_count") };
            let item = items[index];
            // Готовая строка или любой элемент, если строкам обёртка не нужна.
            if self[item].ty.is(T::ListBoxItem) || row_type == T::ContentPresenter {
                self[item].parent = Some(host);
                self.select_row(owner, index, item);
                return item;
            }
        }
        self.loading += 1;
        let row = self.create(row_type, Some(host), scope);
        self[row].generated = true;
        match from_model {
            Some(place) => {
                self[row].context = Some(Rc::new(place));
                if let template @ Value::Template(_) = self.get(owner, p::ItemTemplate) {
                    self.put(row, p::ContentTemplate, Level::Local, template, None);
                }
                self.follow(row, p::Content, self.item_place(owner, index, true));
            }
            None => {
                let State::Items(items) = &self[owner].state else { unreachable!() };
                let item = items[index];
                self.put(row, p::Content, Level::Local, Value::Node(item), None);
            }
        }
        self.finish(row);
        self.unloaded.push(row);
        self.loading -= 1;
        self.select_row(owner, index, row);
        row
    }

    /// Привязывает свойство к точному месту модели.
    fn follow(&mut self, id: NodeId, prop: Prop, place: Option<Place>) {
        self.binds.retain(|b| !(b.node == id && matches!(b.target, BindTarget::Prop(q, _) if q == prop)));
        let Some(place) = place else { return };
        let binding = Binding {
            path: Vec::new(),
            negate: false,
            mode: rustxaml_markup::value::Mode::OneWay,
            source: Default::default(),
            converter: None,
            parameter: None,
            format: None,
            fallback: None,
            on_lost_focus: false,
        };
        let mut bind = Bind::new(id, BindTarget::Prop(prop, Level::Local), Rc::new(binding));
        bind.absolute = Some(place);
        self.binds.push(bind);
    }

    fn select_row(&mut self, owner: NodeId, index: usize, row: NodeId) {
        if self[owner].ty.is(T::Selector) && self[row].ty.is(T::ListBoxItem) {
            let on = self.number(owner, p::SelectedIndex) == index as f32;
            if self.flag(row, p::IsSelected) != on {
                self.put(row, p::IsSelected, Level::Local, Value::Bool(on), None);
            }
        }
    }

    /// Список и номер строки, внутри которой находится элемент.
    pub fn row_of(&self, id: NodeId) -> Option<(NodeId, usize)> {
        let mut inner = id;
        for outer in self.ancestors(id).skip(1) {
            let presenter = match self[outer].ty {
                T::ItemsPresenter => outer,
                _ => {
                    let direct = self[outer].parent.filter(|&q| {
                        self.rows(q).is_some_and(|r| r.panel == Some(outer))
                    });
                    match direct {
                        Some(presenter) => presenter,
                        None => {
                            inner = outer;
                            continue;
                        }
                    }
                }
            };
            let index = self.rows(presenter)?.made.iter().find(|r| r.1 == inner)?.0;
            return Some((self[presenter].scope.templated?, index));
        }
        None
    }

    /// `ItemsPresenter` списка.
    pub fn presenter_of(&self, owner: NodeId) -> Option<NodeId> {
        self.subtree(owner)
            .into_iter()
            .find(|&n| self[n].ty == T::ItemsPresenter && self[n].scope.templated == Some(owner))
    }

    /// Отмечает выбранную строку и то, что показывает закрытый `ComboBox`.
    fn selection_changed(&mut self, id: NodeId) {
        if let Some(presenter) = self.presenter_of(id) {
            let made = self.rows(presenter).map(|r| r.made.clone()).unwrap_or_default();
            for (index, row) in made {
                self.select_row(id, index, row);
            }
        }
        if self[id].ty != T::ComboBox {
            return;
        }
        let index = self.number(id, p::SelectedIndex);
        let index = (index >= 0.0 && (index as usize) < self.item_count(id)).then_some(index as usize);
        let Some(index) = index else {
            self.follow(id, p::SelectionBoxItem, None);
            self.put(id, p::SelectionBoxItem, Level::Local, Value::Null, None);
            return;
        };
        match self.item_place(id, index, true) {
            Some(place) => self.follow(id, p::SelectionBoxItem, Some(place)),
            None => {
                let State::Items(items) = &self[id].state else { return };
                let item = items[index];
                let text = self.content_text(item);
                self.put(id, p::SelectionBoxItem, Level::Local, Value::Text(text), None);
            }
        }
    }

    /// Текст элемента и вложенных в него.
    pub fn content_text(&self, id: NodeId) -> Rc<str> {
        let node = &self[id];
        if node.ty == T::TextBlock {
            return self.text(id, p::Text);
        }
        if node.ty.is(T::ContentControl) || node.ty == T::ContentPresenter {
            return match self.get(id, p::Content) {
                Value::Node(n) if self.exists(n) => self.content_text(n),
                other => other.text(),
            };
        }
        node.children.iter().map(|&c| self.content_text(c)).find(|t| !t.is_empty()).unwrap_or_else(|| "".into())
    }

    // ---- картинки и контуры ----

    pub fn image(&mut self, id: NodeId) -> Option<Rc<Image>> {
        let source = match self.get(id, p::Source) {
            Value::Image(image) => return Some(image),
            other => other.text(),
        };
        if source.is_empty() {
            return None;
        }
        if let State::Image(Some((path, image))) = &self[id].state
            && *path == source
        {
            return image.clone();
        }
        let file = self[id].origin.and_then(|o| self.context.files.get(o.0).cloned());
        let image = self.load_image(file.as_deref(), &source);
        if image.is_none() {
            self.warn(format!("картинка не читается: {source}"));
        }
        self[id].state = State::Image(Some((source, image.clone())));
        image
    }

    pub fn path(&mut self, id: NodeId) -> Option<Rc<Path>> {
        let data = self.text(id, p::Data);
        if let State::Path(Some((text, path))) = &self[id].state
            && *text == data
        {
            return path.clone();
        }
        let path = match Path::parse(&data) {
            Ok(path) => Some(Rc::new(path)),
            Err(e) => {
                if !data.is_empty() {
                    self.warn(format!("контур `{data}`: {e}"));
                }
                None
            }
        };
        self[id].state = State::Path(Some((data, path.clone())));
        path
    }

    /// Место элемента в окне.
    pub fn window_rect(&self, id: NodeId) -> Rect {
        let mut rect = self[id].rect;
        let mut at = id;
        while let Some(parent) = self[at].parent.filter(|&q| self.exists(q)) {
            // Всплывающее содержимое уже стоит в координатах окна.
            if self[parent].ty == T::Popup {
                break;
            }
            let outer = self[parent].rect;
            rect.x += outer.x;
            rect.y += outer.y;
            at = parent;
        }
        rect
    }
}
