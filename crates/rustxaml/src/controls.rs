//! Поведение контролов: содержимое, списки, выбор, всплывающие части.

use std::rc::Rc;

use rustxaml_markup::{
    schema::{Event, Prop, T, p},
    value::{Binding, Seg, snake},
};
use rustxaml_render::{Image, Path, Rect, TextLayout, TextSpan, TextStyle};

use crate::{
    binding::{Bind, BindTarget},
    data::Data,
    edit::Edit,
    grid::Grid,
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

/// Текст, стиль, ширина и куски: пока они те же, раскладывать заново незачем.
pub(crate) type TextKey = (Rc<str>, TextStyle, Option<f32>, Vec<TextSpan>);

#[derive(Debug, Default)]
pub(crate) enum State {
    #[default]
    None,
    Text {
        layout: Option<Rc<TextLayout>>,
        /// Для чего он разложен: текст, стиль, ширина и куски.
        key: Option<TextKey>,
        /// Чьи это куски: `Run` и `LineBreak`.
        pieces: Vec<NodeId>,
    },
    Edit(Box<Edit>),
    Scroll(Scroll),
    Rows(Rows),
    /// Строки, написанные в разметке.
    Items(Vec<NodeId>),
    /// Таблица.
    Grid(Box<Grid>),
    /// Выбранный цвет: оттенок, насыщенность, яркость, непрозрачность.
    Color([f32; 4]),
    Image(Option<(Rc<str>, Option<Rc<Image>>)>),
    Path(Option<(Rc<str>, Option<Rc<Path>>)>),
    /// Живой график; пусто, пока его не показали.
    Chart(Option<Box<crate::chart::Live>>),
}

impl State {
    pub fn for_type(ty: T) -> Self {
        match ty {
            T::TextBlock => State::Text { layout: None, key: None, pieces: Vec::new() },
            T::TextBox | T::PasswordBox | T::RichTextBox => State::Edit(Box::default()),
            T::ScrollViewer => State::Scroll(Scroll::default()),
            T::ItemsPresenter => State::Rows(Rows::default()),
            T::DataGrid => State::Grid(Box::default()),
            _ if ty.is(T::ItemsControl) => State::Items(Vec::new()),
            T::Image => State::Image(None),
            T::Path => State::Path(None),
            T::Chart => State::Chart(None),
            _ => State::None,
        }
    }

    /// Элементы, которые хранятся только здесь.
    pub fn owned(&self) -> Vec<NodeId> {
        match self {
            State::Items(items) => items.clone(),
            State::Grid(grid) => grid.columns.clone(),
            _ => Vec::new(),
        }
    }
}

impl Tree {
    pub fn emit(&mut self, event: Event, source: NodeId, details: Details) {
        self.queue.push_back(Action::Event { event, source, details });
    }

    pub(crate) fn notify(&mut self, event: Event, source: NodeId) {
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
            T::Border | T::Popup | T::Viewbox => {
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
            T::RichTextBox => {
                if self.is_set(id, p::Document) {
                    self.document_set(id);
                } else {
                    self.plain_set(id);
                }
                self.text_replaced(id);
            }
            T::ItemsPresenter => self.layout_dirty = true,
            _ => {}
        }
        self.settle_home(id, p::ContextMenu);
        if ty == T::TabItem {
            self.settle_home(id, p::Content);
        }
        if ty == T::MenuItem || ty == T::TreeViewItem {
            self.count_items(id);
        }
        if ty.is(T::Selector) {
            if !self.is_set(id, p::SelectedIndex) {
                // Строка с IsSelected="True" в разметке, а у вкладок — хотя бы первая.
                let marked = match &self[id].state {
                    State::Items(items) => items.iter().position(|&n| {
                        self[n].ty.is(T::ListBoxItem) && self.flag(n, p::IsSelected)
                    }),
                    _ => None,
                };
                let first = (ty == T::TabControl && self.item_count(id) > 0).then_some(0);
                if let Some(index) = marked.or(first) {
                    self.put(id, p::SelectedIndex, Level::Local, Value::Number(index as f32), None);
                }
            }
            self.selection_changed(id);
        }
        self.composite_built(id);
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
            p::Text if ty == T::RichTextBox => {
                self.plain_set(id);
                self.text_replaced(id);
                self.notify(Event::TextChanged, id);
            }
            p::Document if ty == T::RichTextBox => self.document_set(id),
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
            p::Value if ty.is(T::RangeBase) => {
                self.coerce(id);
                self.notify(Event::ValueChanged, id);
            }
            p::Minimum | p::Maximum => self.coerce(id),
            p::SelectedIndex => {
                self.keep_selected(id);
                self.selection_changed(id);
                self.notify(Event::SelectionChanged, id);
            }
            p::IsFocused if ty == T::DataGrid => self.mark_current(id),
            p::ContextMenu => self.settle_home(id, prop),
            p::Content if ty == T::TabItem => {
                self.settle_home(id, prop);
                if let Some((owner, _)) = self.row_of(id) {
                    self.selection_changed(owner);
                }
            }
            p::IsSelected if ty == T::TreeViewItem => {
                if new.is_true() {
                    self.branch_selected(id);
                }
            }
            p::IsExpanded => {
                self.notify(if new.is_true() { Event::Expanded } else { Event::Collapsed }, id);
            }
            p::IsSubmenuOpen => {
                self.notify(if new.is_true() { Event::SubmenuOpened } else { Event::SubmenuClosed }, id);
            }
            p::Header if ty.is(T::DataGridColumn) => self.header_changed(id),
            p::IsSelected => {
                if new.is_true()
                    && let Some((owner, index)) = self.row_of(id)
                    && !self.is_chosen(owner, index)
                {
                    let mut rows = std::mem::take(&mut self[owner].selected);
                    rows.push(index);
                    self.choose_rows(owner, rows, Some(index));
                }
            }
            p::ItemsSource | p::DisplayMemberPath | p::ItemTemplate | p::ItemsPanel | p::ItemContainerStyle => {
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
            p::SelectionMode => {
                self[id].selected.clear();
                self.selection_changed(id);
            }
            p::RequestedTheme => self.input.theme_changed = true,
            _ => {}
        }
        if self.exists(id) {
            self.composite_changed(id, prop, new);
            self.part_changed(id, prop, new);
        }
    }

    // ---- выбор строк ----

    pub(crate) fn selects_many(&self, owner: NodeId) -> bool {
        self.option(owner, p::SelectionMode) != 0 && matches!(self[owner].ty, T::ListBox | T::DataGrid)
    }

    /// Выбрана ли строка с этим номером в данных.
    pub(crate) fn is_chosen(&self, owner: NodeId, index: usize) -> bool {
        if self.selects_many(owner) {
            self[owner].selected.contains(&index)
        } else {
            self.number(owner, p::SelectedIndex) == index as f32
        }
    }

    /// `SelectedIndex` поменяли снаружи: остальные строки отпускаются.
    fn keep_selected(&mut self, owner: NodeId) {
        if self.choosing || !self.selects_many(owner) {
            return;
        }
        let index = self.number(owner, p::SelectedIndex);
        if index < 0.0 {
            self[owner].selected.clear();
        } else {
            self[owner].selected = vec![index as usize];
            self[owner].anchor = index as usize;
        }
    }

    /// Заменяет выбор целиком; `current` становится `SelectedIndex`.
    pub(crate) fn choose_rows(&mut self, owner: NodeId, rows: Vec<usize>, current: Option<usize>) {
        if !self.selects_many(owner) {
            let index = current.or(rows.first().copied());
            return self.set(owner, p::SelectedIndex, index.map_or(-1.0, |i| i as f32));
        }
        let changed = self[owner].selected != rows;
        self[owner].selected = rows;
        let index = current.map_or(-1.0, |i| i as f32);
        if self.number(owner, p::SelectedIndex) != index {
            self.choosing = true;
            self.set(owner, p::SelectedIndex, index);
            self.choosing = false;
        } else if changed {
            self.selection_changed(owner);
            self.notify(Event::SelectionChanged, owner);
        }
    }

    /// Строки от опорной до этой, в порядке экрана.
    fn range_to(&self, owner: NodeId, index: usize) -> Vec<usize> {
        let (a, b) = (self.view_index(owner, self[owner].anchor), self.view_index(owner, index));
        (a.min(b)..=a.max(b)).map(|v| self.source_index(owner, v)).collect()
    }

    /// Щелчок по строке с учётом Ctrl и Shift.
    pub(crate) fn select_click(&mut self, owner: NodeId, index: usize) {
        let mods = self.input.modifiers;
        let mode = self.option(owner, p::SelectionMode);
        if !self.selects_many(owner) {
            return self.set(owner, p::SelectedIndex, index as f32);
        }
        if mode == 2 && mods.shift {
            let rows = self.range_to(owner, index);
            return self.choose_rows(owner, rows, Some(index));
        }
        self[owner].anchor = index;
        if mode == 1 || mods.command {
            let mut rows = self[owner].selected.clone();
            let had = rows.contains(&index);
            if had { rows.retain(|r| *r != index) } else { rows.push(index) }
            let current = if had { rows.last().copied() } else { Some(index) };
            return self.choose_rows(owner, rows, current);
        }
        self.choose_rows(owner, vec![index], Some(index));
    }

    /// Стрелки: с Shift выделение растёт от опорной строки.
    pub(crate) fn step_select(&mut self, owner: NodeId, index: usize) {
        if self.option(owner, p::SelectionMode) == 2 && self.input.modifiers.shift {
            let rows = self.range_to(owner, index);
            self.choose_rows(owner, rows, Some(index));
        } else if self.option(owner, p::SelectionMode) == 1 && self.selects_many(owner) {
            // Здесь стрелки только ходят, а выбирает пробел.
            let rows = self[owner].selected.clone();
            self[owner].anchor = index;
            let current = Some(index).filter(|i| rows.contains(i)).or(rows.last().copied());
            self.choose_rows(owner, rows, current);
        } else {
            self[owner].anchor = index;
            self.choose_rows(owner, vec![index], Some(index));
        }
    }

    pub(crate) fn select_everything(&mut self, owner: NodeId) {
        if self.selects_many(owner) {
            let rows: Vec<usize> = (0..self.view_count(owner)).map(|v| self.source_index(owner, v)).collect();
            let current = rows.last().copied();
            self.choose_rows(owner, rows, current);
        }
    }

    /// Строит контрол заново: сменился шаблон или стиль.
    fn rebuild(&mut self, id: NodeId, style: bool) {
        self.loading += 1;
        self[id].ready_off();
        // Содержимое принадлежит контролу и переживает смену шаблона.
        for node in self[id].held() {
            if self.node(node).is_some_and(|n| n.home == Some(id)) {
                continue; // показано в другом месте и там остаётся
            }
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
                self[child].parent = self[child].home.filter(|&h| self.exists(h));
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
    pub(crate) fn adopt_children(&mut self, id: NodeId, prop: Prop, created: Vec<NodeId>) {
        if prop == p::Columns {
            if let Some(grid) = self.grid_mut(id) {
                grid.columns = created;
            }
            return;
        }
        for &child in &created {
            if matches!(self[id].state, State::Items(_)) {
                self[child].home = Some(id);
            }
        }
        if let State::Items(items) = &mut self[id].state {
            *items = created;
        } else {
            self[id].children = created;
        }
    }

    /// Элемент из свойства принадлежит `id`, хотя показывается в другом месте.
    pub(crate) fn settle_home(&mut self, id: NodeId, prop: Prop) {
        if let Value::Node(node) = self.get(id, prop)
            && self.exists(node)
        {
            self[node].home = Some(id);
        }
    }

    /// Обновляет `HasItems`: от него зависит стрелка у ветки и пункта меню.
    fn count_items(&mut self, id: NodeId) {
        let any = self.item_count(id) > 0;
        if self.flag(id, p::HasItems) != any {
            self.put(id, p::HasItems, Level::Local, Value::Bool(any), None);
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

    /// Сколько строк на экране: отбор подсказок оставляет не все.
    pub(crate) fn view_count(&self, owner: NodeId) -> usize {
        self[owner].order.as_ref().map_or_else(|| self.item_count(owner), Vec::len)
    }

    /// Номер в данных для строки на экране.
    pub(crate) fn source_index(&self, owner: NodeId, view: usize) -> usize {
        self[owner].order.as_ref().and_then(|o| o.get(view).copied()).unwrap_or(view)
    }

    /// Номер на экране для строки данных.
    pub(crate) fn view_index(&self, owner: NodeId, source: usize) -> usize {
        self[owner].order.as_ref().and_then(|o| o.iter().position(|&i| i == source)).unwrap_or(source)
    }

    /// То, что строка показывает, по номеру в данных.
    pub(crate) fn data_place(&self, owner: NodeId, source: usize) -> Option<Place> {
        let Value::Data(data) = self.get(owner, p::ItemsSource) else { return None };
        let mut place = data.0.clone();
        place.path.push(Seg::Index(source));
        let name = self.text(owner, p::DisplayMemberPath);
        place.path.extend(name.split('.').filter(|n| !n.is_empty()).map(|n| Seg::Field(snake(n).into())));
        Some(place)
    }

    /// Место данных строки вместе с `DisplayMemberPath`.
    fn item_place(&self, owner: NodeId, index: usize, member: bool) -> Option<Place> {
        let Value::Data(data) = self.get(owner, p::ItemsSource) else { return None };
        let mut place = data.0.clone();
        let index = self.source_index(owner, index);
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
        if matches!(self[id].ty, T::MenuItem | T::TreeViewItem) {
            self.count_items(id);
        }
        let resort = self.unsort(id);
        let presenters: Vec<NodeId> =
            self.subtree(id).into_iter().filter(|&n| self[n].ty == T::ItemsPresenter && self[n].scope.templated == Some(id)).collect();
        for presenter in presenters {
            if prop == p::ItemsSource && same_list(old, new) && !resort {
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
            self[id].selected.retain(|&i| i < count);
            if selected >= count as f32 && count > 0 && !self.from_model {
                self.set(id, p::SelectedIndex, -1.0);
            }
            if self[id].ty == T::TabControl && self.number(id, p::SelectedIndex) < 0.0 && count > 0 {
                self.set(id, p::SelectedIndex, 0.0);
            }
            self.selection_changed(id);
        }
        self.layout_dirty = true;
    }

    pub(crate) fn remove_row(&mut self, presenter: NodeId, row: NodeId) {
        let host = self.rows(presenter).and_then(|r| r.panel).unwrap_or(presenter);
        self[host].children.retain(|n| *n != row);
        match self[row].home.filter(|&h| self.exists(h)) {
            Some(home) => self[row].parent = Some(home),
            None => self.destroy(row),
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
            T::TabControl => T::TabItem,
            T::Menu | T::ContextMenu | T::MenuItem => T::MenuItem,
            T::TreeView | T::TreeViewItem => T::TreeViewItem,
            T::DataGrid => T::DataGridRow,
            T::AutoSuggestBox => T::ComboBoxItem,
            T::NavigationView => T::NavigationViewItem,
            _ => T::ContentPresenter,
        };
        // Подпись вкладки, пункта и ветки лежит в Header.
        let headed = matches!(row_type, T::TabItem | T::MenuItem | T::TreeViewItem);
        let (shown, template_prop) =
            if headed { (p::Header, p::HeaderTemplate) } else { (p::Content, p::ContentTemplate) };
        let scope = Scope { level: Level::Local, ..self[owner].scope };
        let from_model = self.item_place(owner, index, false);
        if from_model.is_none() {
            let State::Items(items) = &self[owner].state else { unreachable!("проверено в item_count") };
            let item = items[self.source_index(owner, index)];
            // Готовая строка или любой элемент, если строкам обёртка не нужна.
            let ty = self[item].ty;
            let ready = ty == row_type
                || ty == T::Separator
                || row_type == T::ContentPresenter
                || (ty.is(T::ListBoxItem) && row_type.is(T::ListBoxItem));
            if ready {
                self[item].parent = Some(host);
                self.prepare_row(owner, index, item);
                self.select_row(owner, index, item);
                return item;
            }
        }
        self.loading += 1;
        let row = self.create(row_type, Some(host), scope);
        self[row].generated = true;
        self.prepare_row(owner, index, row);
        match from_model {
            Some(place) => {
                self[row].context = Some(Rc::new(place));
                if let Value::Template(template) = self.get(owner, p::ItemTemplate) {
                    if row_type == T::TreeViewItem || row_type == T::MenuItem {
                        // Вложенные строки показываются так же.
                        self.put(row, p::ItemTemplate, Level::Local, Value::Template(template.clone()), None);
                        if let Some(items) = &template.items {
                            self.bind(row, p::ItemsSource, Level::Local, items);
                        }
                    }
                    self.put(row, template_prop, Level::Local, Value::Template(template), None);
                }
                if row_type == T::TreeViewItem || row_type == T::MenuItem {
                    let member = self.get(owner, p::DisplayMemberPath);
                    self.put(row, p::DisplayMemberPath, Level::Local, member, None);
                }
                // Строка таблицы показывает поля сама, через столбцы.
                if row_type != T::DataGridRow {
                    self.follow(row, shown, self.item_place(owner, index, true));
                }
            }
            None => {
                let State::Items(items) = &self[owner].state else { unreachable!() };
                let item = items[self.source_index(owner, index)];
                self.put(row, shown, Level::Local, Value::Node(item), None);
            }
        }
        self.finish(row);
        self.unloaded.push(row);
        self.loading -= 1;
        self.select_row(owner, index, row);
        row
    }

    /// Свойства строки, которые зависят от списка и её места в нём.
    fn prepare_row(&mut self, owner: NodeId, index: usize, row: NodeId) {
        let owner_type = self[owner].ty;
        match self[row].ty {
            T::MenuItem => {
                let top = owner_type == T::Menu;
                self.put(row, p::IsTopLevel, Level::Local, Value::Bool(top), None);
            }
            T::TreeViewItem if owner_type == T::TreeViewItem => {
                let left = self.sides(owner, p::Indent)[0] + 16.0;
                self.put(row, p::Indent, Level::Local, Value::Thickness([left, 0.0, 0.0, 0.0]), None);
            }
            T::DataGridRow => {
                self.put(row, p::IsAlternate, Level::Local, Value::Bool(index % 2 == 1), None);
                if index % 2 == 1
                    && let brush @ Value::Brush(_) = self.get(owner, p::AlternatingRowBackground)
                {
                    self.put(row, p::Background, Level::Local, brush, None);
                }
            }
            _ => {}
        }
        if let style @ Value::Style(_) = self.get(owner, p::ItemContainerStyle) {
            if !self.is_set(row, p::Style) && self[row].ty != T::Separator {
                self.put(row, p::Style, Level::Local, style.clone(), None);
            }
            if owner_type == T::TreeViewItem || owner_type == T::TreeView {
                self.put(row, p::ItemContainerStyle, Level::Local, style, None);
            }
        }
    }

    /// Привязывает свойство к точному месту модели.
    pub(crate) fn follow(&mut self, id: NodeId, prop: Prop, place: Option<Place>) {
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
            let on = self.is_chosen(owner, self.source_index(owner, index));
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
            let owner = self[presenter].scope.templated?;
            return Some((owner, self.source_index(owner, index)));
        }
        None
    }

    /// Номер строки данных: пункты меню сами строками не считаются.
    pub(crate) fn data_row(&self, id: NodeId) -> Option<usize> {
        let (owner, index) = self.row_of(id)?;
        match self[owner].ty {
            T::Menu | T::ContextMenu | T::MenuItem => self.data_row(owner),
            _ => Some(index),
        }
    }

    /// `ItemsPresenter` списка.
    pub fn presenter_of(&self, owner: NodeId) -> Option<NodeId> {
        self.subtree(owner)
            .into_iter()
            .find(|&n| self[n].ty == T::ItemsPresenter && self[n].scope.templated == Some(owner))
    }

    /// Отмечает выбранную строку и то, что показывает закрытый `ComboBox`.
    pub(crate) fn selection_changed(&mut self, id: NodeId) {
        if let Some(presenter) = self.presenter_of(id) {
            let made = self.rows(presenter).map(|r| r.made.clone()).unwrap_or_default();
            for (index, row) in made {
                self.select_row(id, index, row);
            }
        }
        match self[id].ty {
            T::ComboBox => {}
            T::TabControl | T::NavigationView => return self.show_tab(id),
            T::DataGrid => return self.mark_current(id),
            _ => return,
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

    /// Показывает содержимое выбранной вкладки.
    fn show_tab(&mut self, id: NodeId) {
        let index = self.number(id, p::SelectedIndex);
        let index = (index >= 0.0 && (index as usize) < self.item_count(id)).then_some(index as usize);
        let item = match (&self[id].state, index) {
            (State::Items(items), Some(i)) => items.get(i).copied(),
            _ => None,
        };
        let place = index.and_then(|i| self.item_place(id, i, false));
        let content = match item {
            Some(item) if self[item].ty == T::TabItem => self.get(item, p::Content),
            Some(item) if self[item].ty == T::NavigationViewItem => self.get(item, p::Page),
            _ => Value::Null,
        };
        // Пункт без своей страницы оставляет общее содержимое.
        let menu = self[id].ty == T::NavigationView;
        let content = if menu && content.is_null() { self.get(id, p::Content) } else { content };
        let place = place.filter(|_| !menu);
        // Фокус не остаётся на том, чего больше не видно.
        if let Value::Node(old) = self.get(id, p::SelectedContent)
            && content != Value::Node(old)
            && self.input.focus.is_some_and(|f| self.exists(f) && self.is_inside(f, old))
        {
            self.clear_focus();
        }
        if let (Value::Node(node), Some(item)) = (&content, item)
            && self.exists(*node)
            && self[*node].context.is_none()
        {
            self[*node].context = self[item].context.clone();
        }
        if place.is_some() {
            self.follow(id, p::SelectedContent, place);
        } else {
            self.follow(id, p::SelectedContent, None);
            self.put(id, p::SelectedContent, Level::Local, content, None);
        }
    }

    /// Текст элемента и вложенных в него.
    pub fn content_text(&self, id: NodeId) -> Rc<str> {
        let node = &self[id];
        if node.ty == T::TextBlock {
            return self.block_text(id);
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
            if self[parent].ty == T::Viewbox {
                rect = self.out_of_viewbox(parent, rect);
            }
            let outer = self[parent].rect;
            rect.x += outer.x;
            rect.y += outer.y;
            at = parent;
        }
        rect
    }
}
