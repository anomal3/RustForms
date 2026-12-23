//! Таблица: столбцы, ширины, сортировка, правка ячеек.
//!
//! `SelectedIndex` и `row_of` везде говорят о номере в данных модели, а номер на экране
//! (после сортировки) знает только этот файл и `ItemsPresenter`.

use std::{cmp::Ordering, rc::Rc};

use rustforms_platform::input::Key;
use rustxaml_markup::{
    schema::{Event, T, p},
    value::{Binding, GridLength, Mode, snake},
};
use rustxaml_render::{Point, Rect};

use crate::{
    binding::Reader,
    controls::State,
    data::{Data, Seg},
    tree::{Level, NodeId, Scope, Tree},
    value::Value,
};

/// Уже этого столбец мышью не сделать.
const LEAST_WIDTH: f32 = 24.0;

#[derive(Debug, Default)]
pub(crate) struct Grid {
    pub columns: Vec<NodeId>,
    /// Ширины на экране.
    widths: Vec<f32>,
    /// Самое широкое содержимое из показанного — для `Auto`.
    content: Vec<f32>,
    /// Что пользователь задал мышью; NaN — по содержимому.
    chosen: Vec<Option<f32>>,
    /// Столбец и «по убыванию».
    sort: Option<(usize, bool)>,
    /// Столбец текущей ячейки.
    current: usize,
    edit: Option<Editing>,
}

#[derive(Clone, Copy, Debug)]
struct Editing {
    cell: NodeId,
    editor: NodeId,
    column: usize,
    /// Клавиша, которой закончили правку.
    after: Option<Key>,
}

/// Столбец, край которого тянут мышью.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Resize {
    grid: NodeId,
    column: usize,
    mouse: f32,
    width: f32,
}

fn compare(a: &Data, b: &Data) -> Ordering {
    let rank = |d: &Data| match d {
        Data::Null | Data::Object | Data::List(_) => 0,
        Data::Bool(_) => 1,
        Data::Number(_) => 2,
        Data::Text(_) => 3,
    };
    match (a, b) {
        (Data::Bool(a), Data::Bool(b)) => a.cmp(b),
        (Data::Number(a), Data::Number(b)) => a.total_cmp(b),
        // Без учёта регистра; одинаковые различаются регистром, чтобы порядок не прыгал.
        (Data::Text(a), Data::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)),
        _ => rank(a).cmp(&rank(b)),
    }
}

impl Tree {
    pub fn grid(&self, id: NodeId) -> Option<&Grid> {
        match &self.node(id)?.state {
            State::Grid(g) => Some(g),
            _ => None,
        }
    }

    pub fn grid_mut(&mut self, id: NodeId) -> Option<&mut Grid> {
        match &mut self[id].state {
            State::Grid(g) => Some(g),
            _ => None,
        }
    }

    pub(crate) fn grid_of(&self, id: NodeId) -> Option<NodeId> {
        self.ancestors(id).find(|&n| self[n].ty == T::DataGrid)
    }

    fn columns(&self, grid: NodeId) -> Vec<NodeId> {
        self.grid(grid).map(|g| g.columns.clone()).unwrap_or_default()
    }

    // ---- ширины ----

    /// Раздаёт ширины столбцам, когда известно место.
    fn solve_columns(&mut self, grid: NodeId, available: f32, headers: &[f32]) {
        let columns = self.columns(grid);
        let lengths: Vec<GridLength> = columns
            .iter()
            .map(|&c| match self.get(c, p::ColumnWidth) {
                Value::GridLengths(l) => l.first().copied().unwrap_or(GridLength::Auto),
                _ => GridLength::Auto,
            })
            .collect();
        let Some(g) = self.grid_mut(grid) else { return };
        g.content.resize(columns.len(), 0.0);
        g.chosen.resize(columns.len(), None);
        let mut shares = 0.0;
        let mut widths: Vec<f32> = Vec::new();
        for (i, length) in lengths.iter().enumerate() {
            let auto = g.content[i].max(headers.get(i).copied().unwrap_or(0.0)).max(LEAST_WIDTH);
            widths.push(match (g.chosen[i], length) {
                (Some(v), _) if !v.is_nan() => v,
                (None, GridLength::Pixels(v)) => *v,
                (None, GridLength::Star(v)) if available.is_finite() => {
                    shares += v;
                    0.0
                }
                _ => auto,
            });
        }
        let rest = (available - widths.iter().sum::<f32>()).max(0.0);
        for (i, length) in lengths.iter().enumerate() {
            if let (None, GridLength::Star(v)) = (g.chosen[i], length)
                && shares > 0.0
            {
                widths[i] = (rest * v / shares).max(LEAST_WIDTH * 2.0);
            }
        }
        if g.widths != widths {
            g.widths = widths;
            // Ячейки строк измерены под прежние ширины.
            self.layout_dirty |= self.softly;
        }
    }

    pub(crate) fn measure_headers(&mut self, id: NodeId, given: (f32, f32)) -> (f32, f32) {
        let Some(grid) = self.grid_of(id) else { return (0.0, 0.0) };
        let hidden = self.option(grid, p::HeadersVisibility) == 1;
        self.ensure_headers(id, grid);
        let headers = self[id].children.clone();
        let wanted: Vec<f32> =
            headers.iter().map(|&h| self.measure(h, (f32::INFINITY, given.1)).0).collect();
        self.solve_columns(grid, given.0, &wanted);
        let widths = self.grid(grid).map(|g| g.widths.clone()).unwrap_or_default();
        let mut height = 0.0f32;
        for (&header, &width) in headers.iter().zip(&widths) {
            height = height.max(self.measure(header, (width, given.1)).1);
        }
        (widths.iter().sum::<f32>().min(given.0), if hidden { 0.0 } else { height })
    }

    pub(crate) fn arrange_headers(&mut self, id: NodeId, c: Rect) {
        let Some(grid) = self.grid_of(id) else { return };
        // Заголовки едут вбок вместе со строками.
        let presenter = self.presenter_of(grid);
        let area = presenter.and_then(|q| self.ancestors(q).find_map(|n| self.scroll(n)));
        let x = area.map_or(0.0, |s| s.x);
        self.arrange_columns(id, grid, Rect { x: c.x - x, ..c }, x);
    }

    pub(crate) fn arrange_cells(&mut self, id: NodeId, c: Rect) {
        if let Some(grid) = self.grid_of(id) {
            let x = self.scrolled(grid);
            self.arrange_columns(id, grid, c, x);
        }
    }

    /// Насколько строки таблицы прокручены вбок.
    fn scrolled(&self, grid: NodeId) -> f32 {
        let presenter = self.presenter_of(grid);
        presenter.and_then(|q| self.ancestors(q).find_map(|n| self.scroll(n))).map_or(0.0, |s| s.x)
    }

    /// Закреплённые столбцы возвращаются на `scrolled`: для глаза они стоят на месте.
    fn arrange_columns(&mut self, id: NodeId, grid: NodeId, c: Rect, scrolled: f32) {
        let widths = self.grid(grid).map(|g| g.widths.clone()).unwrap_or_default();
        let frozen = self.number(grid, p::FrozenColumnCount) as usize;
        let mut x = c.x;
        for (i, (child, width)) in self[id].children.clone().into_iter().zip(widths).enumerate() {
            let shift = if i < frozen { scrolled } else { 0.0 };
            self.arrange(child, Rect::new(x + shift, c.y, width, c.height));
            x += width;
        }
    }

    /// Сколько ячеек закреплено и где они кончаются — внутри строки или заголовков.
    pub(crate) fn frozen_edge(&self, id: NodeId) -> Option<(usize, f32)> {
        if !matches!(self[id].ty, T::DataGridCellsPresenter | T::DataGridColumnHeadersPresenter) {
            return None;
        }
        let count = self.number(self.grid_of(id)?, p::FrozenColumnCount) as usize;
        let last = *self[id].children.get(count.checked_sub(1)?.min(self[id].children.len().checked_sub(1)?))?;
        let r = self[last].rect;
        Some((count, r.x + r.width))
    }

    // ---- перестановка столбцов ----

    /// Заголовок тащат: перед каким столбцом он встанет.
    pub(crate) fn reorder_drag(&mut self, header: NodeId, at: Point) {
        let from = self.input.last_press().unwrap_or(at);
        let Some(grid) = self.grid_of(header) else { return };
        if (at.x - from.x).abs() < 6.0 && self.input.reorder.is_none() || !self.flag(grid, p::CanUserReorderColumns) {
            return;
        }
        let headers = self.headers_of(grid);
        let Some(own) = headers.iter().position(|&n| n == header) else { return };
        let to = headers
            .iter()
            .position(|&n| {
                let r = self.window_rect(n);
                at.x < r.x + r.width / 2.0
            })
            .unwrap_or(headers.len());
        self.input.reorder = Some((grid, own, to));
        self.paint_dirty = true;
    }

    /// Черта на месте, куда встанет столбец: x внутри полосы заголовков.
    pub(crate) fn reorder_mark(&self, presenter: NodeId) -> Option<f32> {
        let (grid, own, to) = self.input.reorder?;
        if self.grid_of(presenter) != Some(grid) || to == own || to == own + 1 {
            return None;
        }
        let children = &self[presenter].children;
        match children.get(to) {
            Some(&n) => Some(self[n].rect.x),
            None => children.last().map(|&n| self[n].rect.x + self[n].rect.width),
        }
    }

    /// Ставит столбец `from` перед столбцом `to`.
    pub(crate) fn move_column(&mut self, grid: NodeId, from: usize, to: usize) {
        fn shift<X>(list: &mut Vec<X>, from: usize, to: usize) {
            if from < list.len() {
                let x = list.remove(from);
                list.insert(to.min(list.len()), x);
            }
        }
        let to = if to > from { to - 1 } else { to };
        let count = self.columns(grid).len();
        if from >= count || to >= count || from == to {
            return;
        }
        self.end_edit(grid);
        let headers = self.subtree(grid).into_iter().find(|&n| self[n].ty == T::DataGridColumnHeadersPresenter);
        if let Some(headers) = headers {
            shift(&mut self[headers].children, from, to);
        }
        let g = self.grid_mut(grid).expect("это таблица");
        let place = |i: usize| match i {
            i if i == from => to,
            i if from < i && i <= to => i - 1,
            i if to <= i && i < from => i + 1,
            i => i,
        };
        g.sort = g.sort.map(|(c, down)| (place(c), down));
        g.current = place(g.current);
        shift(&mut g.columns, from, to);
        shift(&mut g.widths, from, to);
        shift(&mut g.content, from, to);
        shift(&mut g.chosen, from, to);
        if let Some(presenter) = self.presenter_of(grid) {
            self.drop_rows(presenter);
        }
        self.layout_dirty = true;
        self.notify(Event::ColumnReordered, grid);
    }

    pub(crate) fn measure_cells(&mut self, id: NodeId, given: (f32, f32)) -> (f32, f32) {
        let Some(grid) = self.grid_of(id) else { return (0.0, 0.0) };
        self.ensure_cells(id, grid);
        let columns = self.columns(grid);
        let mut height = 0.0f32;
        let mut total = 0.0;
        for (i, cell) in self[id].children.clone().into_iter().enumerate() {
            let g = self.grid(grid).expect("это таблица");
            let width = g.widths.get(i).copied().unwrap_or(LEAST_WIDTH);
            let fixed = matches!(g.chosen.get(i), Some(Some(v)) if !v.is_nan());
            let auto = match self.get(columns[i], p::ColumnWidth) {
                Value::GridLengths(l) => matches!(l.first(), Some(GridLength::Auto)),
                _ => false,
            } || matches!(self.grid(grid).and_then(|g| g.chosen.get(i).copied()), Some(Some(v)) if v.is_nan());
            if auto && !fixed && !self.flag(cell, p::IsEditing) {
                let wanted = self.measure(cell, (f32::INFINITY, given.1)).0.min(600.0);
                let g = self.grid_mut(grid).expect("это таблица");
                if wanted > g.content[i] + 0.5 {
                    g.content[i] = wanted;
                    self.layout_dirty = true; // столбец станет шире: нужен ещё проход
                }
            }
            height = height.max(self.measure(cell, (width, given.1)).1);
            total += width;
        }
        (total, height)
    }

    // ---- заголовки и ячейки ----

    fn ensure_headers(&mut self, id: NodeId, grid: NodeId) {
        let columns = self.columns(grid);
        if self[id].children.len() == columns.len() {
            return;
        }
        self.loading += 1;
        let scope = Scope { level: Level::Local, ..self[grid].scope };
        for column in columns.into_iter().skip(self[id].children.len()) {
            let header = self.create(T::DataGridColumnHeader, Some(id), scope);
            self[header].generated = true;
            self.put_header(header, column);
            self.finish(header);
            let resizable =
                self.flag(grid, p::CanUserResizeColumns) && self.flag(column, p::CanUserResize);
            if !resizable && let Some(gripper) = self.part(header, "Gripper") {
                self.put(gripper, p::Visibility, Level::Local, Value::Enum(1), None);
            }
            self[id].children.push(header);
        }
        self.loading -= 1;
        self.mark_sorted(grid);
    }

    fn put_header(&mut self, header: NodeId, column: NodeId) {
        let content = self.get(column, p::Header);
        if let Value::Node(node) = content
            && self.exists(node)
        {
            self[node].home = Some(column);
        }
        self.put(header, p::Content, Level::Local, content, None);
    }

    fn headers_of(&self, grid: NodeId) -> Vec<NodeId> {
        self.subtree(grid)
            .into_iter()
            .find(|&n| self[n].ty == T::DataGridColumnHeadersPresenter)
            .map(|n| self[n].children.clone())
            .unwrap_or_default()
    }

    /// Текст заголовка изменился, например пришёл по привязке.
    pub(crate) fn header_changed(&mut self, column: NodeId) {
        let Some(grid) = self.grid_of(column) else { return };
        let Some(i) = self.columns(grid).iter().position(|&c| c == column) else { return };
        if let Some(&header) = self.headers_of(grid).get(i) {
            self.put_header(header, column);
        }
    }

    fn ensure_cells(&mut self, id: NodeId, grid: NodeId) {
        let columns = self.columns(grid);
        if self[id].children.len() == columns.len() {
            return;
        }
        self.loading += 1;
        let scope = Scope { level: Level::Local, ..self[grid].scope };
        for column in columns.into_iter().skip(self[id].children.len()) {
            let cell = self.create(T::DataGridCell, Some(id), scope);
            self[cell].generated = true;
            self[id].children.push(cell);
            self.fill_cell(cell, column, grid);
            self.finish(cell);
        }
        self.loading -= 1;
        if let Some(row) = self[id].scope.templated.filter(|&r| self.exists(r)) {
            self.mark_row(grid, row);
        }
    }

    /// Поле строки, которое показывает столбец.
    fn column_binding(&self, column: NodeId) -> Option<Rc<Binding>> {
        match self.get(column, p::Binding) {
            Value::Binding(b) => Some(b),
            _ => None,
        }
    }

    fn is_read_only(&self, grid: NodeId, column: NodeId) -> bool {
        self.flag(grid, p::IsReadOnly) || self.flag(column, p::IsReadOnly)
    }

    /// Обычное, не для правки, содержимое ячейки.
    fn fill_cell(&mut self, cell: NodeId, column: NodeId, grid: NodeId) {
        let scope = self[cell].scope;
        let binding = self.column_binding(column);
        let center = Value::Enum(1);
        self.loading += 1;
        let node = match self[column].ty {
            T::DataGridTextColumn => {
                let text = self.create(T::TextBlock, Some(cell), scope);
                self.put(text, p::TextTrimming, Level::Local, Value::Enum(1), None);
                self.put(text, p::VerticalAlignment, Level::Local, center, None);
                let align = self.get(column, p::TextAlignment);
                self.put(text, p::TextAlignment, Level::Local, align, None);
                if let Some(binding) = binding {
                    let shown = Binding { mode: Mode::OneWay, ..(*binding).clone() };
                    self.bind(text, p::Text, Level::Local, &Rc::new(shown));
                }
                Some(text)
            }
            T::DataGridCheckBoxColumn => {
                let check = self.create(T::CheckBox, Some(cell), scope);
                self.put(check, p::Padding, Level::Local, Value::Thickness([0.0; 4]), None);
                self.put(check, p::MinWidth, Level::Local, Value::Number(0.0), None);
                self.put(check, p::MinHeight, Level::Local, Value::Number(0.0), None);
                self.put(check, p::HorizontalAlignment, Level::Local, center.clone(), None);
                self.put(check, p::VerticalAlignment, Level::Local, center, None);
                self.put(check, p::IsTabStop, Level::Local, Value::Bool(false), None);
                if self.is_read_only(grid, column) {
                    self.put(check, p::IsHitTestVisible, Level::Local, Value::Bool(false), None);
                }
                if let Some(binding) = binding {
                    self.bind(check, p::IsChecked, Level::Local, &binding);
                }
                Some(check)
            }
            _ => None,
        };
        match node {
            Some(node) => {
                self.finish(node);
                self.put(cell, p::Content, Level::Local, Value::Node(node), None);
            }
            None => {
                let template = self.get(column, p::CellTemplate);
                self.put(cell, p::ContentTemplate, Level::Local, template, None);
                let place = self.place(cell);
                self.follow(cell, p::Content, Some((*place).clone()));
            }
        }
        self.loading -= 1;
    }

    /// Строка на экране и её ячейки.
    fn cells_of(&self, row: NodeId) -> Vec<NodeId> {
        self.subtree(row)
            .into_iter()
            .find(|&n| self[n].ty == T::DataGridCellsPresenter)
            .map(|n| self[n].children.clone())
            .unwrap_or_default()
    }

    fn made_row(&self, grid: NodeId, source: usize) -> Option<NodeId> {
        let view = self.view_index(grid, source);
        let rows = self.rows(self.presenter_of(grid)?)?;
        rows.made.iter().find(|r| r.0 == view).map(|r| r.1)
    }

    /// Таблица, номер строки в данных, столбец и ячейка вокруг элемента.
    fn cell_at(&self, id: NodeId) -> Option<(NodeId, usize, usize, NodeId)> {
        let cell = self.ancestors(id).find(|&n| self[n].ty == T::DataGridCell)?;
        let column = self[self[cell].parent?].children.iter().position(|&n| n == cell)?;
        let row = self.ancestors(cell).find(|&n| self[n].ty == T::DataGridRow)?;
        let (grid, index) = self.row_of(row)?;
        Some((grid, index, column, cell))
    }

    /// Отмечает текущую ячейку выбранной строки.
    pub(crate) fn mark_current(&mut self, grid: NodeId) {
        let Some(presenter) = self.presenter_of(grid) else { return };
        let rows = self.rows(presenter).map(|r| r.made.clone()).unwrap_or_default();
        for (_, row) in rows {
            self.mark_row(grid, row);
        }
    }

    fn mark_row(&mut self, grid: NodeId, row: NodeId) {
        let current = self.grid(grid).map_or(0, |g| g.current);
        let main = self.row_of(row).is_some_and(|(_, i)| self.number(grid, p::SelectedIndex) == i as f32);
        // Пока строка только создаётся, номера у неё ещё нет.
        let main = main || (!self.selects_many(grid) && self.flag(row, p::IsSelected));
        let active = main && self.flag(grid, p::IsFocused);
        for (i, cell) in self.cells_of(row).into_iter().enumerate() {
            let on = active && i == current;
            if self.flag(cell, p::IsCurrent) != on {
                self.put(cell, p::IsCurrent, Level::Local, Value::Bool(on), None);
            }
        }
    }

    // ---- мышь ----

    /// Нажатие внутри таблицы; `true` — больше ничего делать не нужно.
    pub(crate) fn grid_press(&mut self, id: NodeId, clicks: u32) -> bool {
        let header = self.ancestors(id).find(|&n| self[n].ty == T::DataGridColumnHeader);
        if let Some(header) = header {
            let gripper = self.part(header, "Gripper").is_some_and(|g| self.is_inside(id, g));
            let Some(grid) = self.grid_of(header).filter(|_| gripper) else { return false };
            let column = self[header].parent.and_then(|q| self[q].children.iter().position(|&n| n == header));
            let Some(column) = column else { return false };
            if clicks == 2 {
                // Двойной щелчок по краю подбирает ширину под содержимое.
                if let Some(g) = self.grid_mut(grid) {
                    g.chosen[column] = Some(f32::NAN);
                }
                self.layout_dirty = true;
                return true;
            }
            let width = self[header].rect.width;
            self.input.resize = Some(Resize { grid, column, mouse: self.input.mouse.x, width });
            self.input.pressed = Some(header);
            return true;
        }
        let Some((grid, row, column, cell)) = self.cell_at(id) else { return false };
        if !self.is_enabled(grid) || self.flag(cell, p::IsEditing) {
            return false;
        }
        let own = self.ancestors(id).take_while(|&n| n != cell).any(|n| self[n].ty.is(T::Control));
        if !own || self[self.columns(grid)[column]].ty == T::DataGridCheckBoxColumn {
            // Сначала фокус: прежняя правка должна закончиться до смены строки.
            self.focus(grid, false);
        }
        if let Some(g) = self.grid_mut(grid) {
            g.current = column;
        }
        self.select_click(grid, row);
        self.mark_current(grid);
        if clicks == 2 && !own {
            self.begin_edit(grid, None);
        }
        false
    }

    pub(crate) fn resize_drag(&mut self, r: Resize) {
        let width = (r.width + self.input.mouse.x - r.mouse).max(LEAST_WIDTH);
        if self.exists(r.grid)
            && let Some(g) = self.grid_mut(r.grid)
            && let Some(slot) = g.chosen.get_mut(r.column)
        {
            *slot = Some(width);
            self.layout_dirty = true;
        }
    }

    // ---- сортировка ----

    pub(crate) fn sort_by_header(&mut self, header: NodeId) {
        let Some(grid) = self.grid_of(header) else { return };
        let column = self[header].parent.and_then(|q| self[q].children.iter().position(|&n| n == header));
        let Some(column) = column else { return };
        let node = self.columns(grid)[column];
        let known = self.column_binding(node).is_some() || !self.text(node, p::SortMemberPath).is_empty();
        if !known || !self.flag(grid, p::CanUserSortColumns) || !self.flag(node, p::CanUserSort) {
            return;
        }
        let down = matches!(self.grid(grid).and_then(|g| g.sort), Some((c, false)) if c == column);
        self.sort_grid(grid, Some((column, down)));
        self.notify(Event::Sorted, grid);
    }

    /// Просит упорядочить строки; `None` — вернуть порядок данных.
    pub(crate) fn sort_grid(&mut self, grid: NodeId, sort: Option<(usize, bool)>) {
        let Some(g) = self.grid_mut(grid) else { return };
        g.sort = sort.filter(|s| s.0 < g.columns.len());
        self.unsorted.push(grid);
        self.mark_sorted(grid);
        // Привязки перечитываются только после изменений.
        self.layout_dirty = true;
    }

    fn mark_sorted(&mut self, grid: NodeId) {
        let sort = self.grid(grid).and_then(|g| g.sort);
        for (i, header) in self.headers_of(grid).into_iter().enumerate() {
            let direction = match sort {
                Some((column, down)) if column == i => 1 + u8::from(down),
                _ => 0,
            };
            self.put(header, p::SortDirection, Level::Local, Value::Enum(direction), None);
        }
    }

    /// Список сменился: прежний порядок строк неверен. `true` — строки надо строить заново.
    pub(crate) fn unsort(&mut self, id: NodeId) -> bool {
        let waits = match self[id].ty {
            T::DataGrid => self.grid(id).is_some_and(|g| g.sort.is_some()),
            T::AutoSuggestBox => true,
            _ => false,
        };
        self[id].order = None;
        if waits {
            self.unsorted.push(id);
        }
        waits
    }

    /// Упорядочивает таблицы, которые этого ждут: данные модели видны только отсюда.
    pub(crate) fn sort_grids(&mut self, read: &Reader) -> bool {
        let mut waiting = std::mem::take(&mut self.unsorted);
        waiting.dedup();
        waiting.retain(|&g| self.exists(g));
        for &id in &waiting {
            if self[id].ty != T::DataGrid {
                self.match_typed(id, read);
                continue;
            }
            let order = self.sorted_order(id, read);
            self[id].order = Some(order).filter(|o| !o.is_empty());
            if let Some(presenter) = self.presenter_of(id) {
                self.drop_rows(presenter);
            }
            self.layout_dirty = true;
        }
        !waiting.is_empty()
    }

    fn sorted_order(&self, id: NodeId, read: &Reader) -> Vec<usize> {
        let Some((column, down)) = self.grid(id).and_then(|g| g.sort) else { return Vec::new() };
        let Value::Data(data) = self.get(id, p::ItemsSource) else { return Vec::new() };
        let place = &data.0;
        let node = self.columns(id)[column];
        let member = self.text(node, p::SortMemberPath);
        let path: Vec<Seg> = if member.is_empty() {
            self.column_binding(node).map(|b| b.path.clone()).unwrap_or_default()
        } else {
            member.split('.').filter(|n| !n.is_empty()).map(|n| Seg::Field(snake(n).into())).collect()
        };
        let mut keys: Vec<(Data, usize)> = (0..self.item_count(id))
            .map(|i| {
                let mut full = place.path.clone();
                full.push(Seg::Index(i));
                full.extend(path.iter().cloned());
                (read(place.component, &full).unwrap_or(Data::Null), i)
            })
            .collect();
        keys.sort_by(|a, b| if down { compare(&b.0, &a.0) } else { compare(&a.0, &b.0) });
        keys.into_iter().map(|k| k.1).collect()
    }

    // ---- правка ----

    /// Открывает правку текущей ячейки; `typed` заменяет прежний текст.
    pub(crate) fn begin_edit(&mut self, grid: NodeId, typed: Option<String>) -> bool {
        let selected = self.number(grid, p::SelectedIndex);
        let Some(column_index) = self.grid(grid).map(|g| g.current) else { return false };
        let Some(&column) = self.columns(grid).get(column_index) else { return false };
        if selected < 0.0 || self[column].ty != T::DataGridTextColumn || self.is_read_only(grid, column) {
            return false;
        }
        // Как вернуть преобразованное значение в модель, неизвестно.
        let Some(binding) = self.column_binding(column).filter(|b| b.converter.is_none()) else { return false };
        self.scroll_to_row(grid, selected as usize);
        self.layout();
        let row = self.made_row(grid, selected as usize);
        let Some(cell) = row.and_then(|r| self.cells_of(r).get(column_index).copied()) else { return false };
        self.end_edit(grid);
        let raw = Binding { mode: Mode::TwoWay, format: None, on_lost_focus: true, ..(*binding).clone() };
        let scope = self[cell].scope;
        self.loading += 1;
        let editor = self.create(T::TextBox, Some(cell), scope);
        self.put(editor, p::MinHeight, Level::Local, Value::Number(0.0), None);
        self.put(editor, p::MinWidth, Level::Local, Value::Number(0.0), None);
        self.put(editor, p::Padding, Level::Local, Value::Thickness([11.0, 5.0, 11.0, 5.0]), None);
        let align = self.get(column, p::TextAlignment);
        self.put(editor, p::TextAlignment, Level::Local, align, None);
        self.put(editor, p::VerticalAlignment, Level::Local, Value::Enum(1), None);
        self.bind(editor, p::Text, Level::Local, &Rc::new(raw));
        self.finish(editor);
        self.loading -= 1;
        self.swap_cell(cell, Some(editor));
        self.put(cell, p::IsEditing, Level::Local, Value::Bool(true), None);
        if let Some(g) = self.grid_mut(grid) {
            g.edit = Some(Editing { cell, editor, column: column_index, after: None });
        }
        self.input.fresh_editor = Some((editor, typed));
        self.focus(editor, false);
        true
    }

    /// Меняет содержимое ячейки и удаляет прежнее.
    fn swap_cell(&mut self, cell: NodeId, new: Option<NodeId>) {
        let old = self.get(cell, p::Content);
        if let Some(new) = new {
            self.put(cell, p::Content, Level::Local, Value::Node(new), None);
        }
        if let Value::Node(old) = old {
            if let Some(parent) = self.node(old).and_then(|n| n.parent).filter(|&q| self.exists(q)) {
                self[parent].children.retain(|&n| n != old);
            }
            self.destroy(old);
        }
    }

    /// Текст из модели попал в поле правки: он выделяется целиком.
    pub(crate) fn editor_filled(&mut self, node: NodeId) {
        if self.input.fresh_editor.as_ref().is_none_or(|e| e.0 != node) {
            return;
        }
        let typed = self.input.fresh_editor.take().and_then(|e| e.1);
        self.select_all(node);
        if let Some(text) = typed {
            self.edit_input(node, &text);
        }
    }

    /// Возвращает ячейке обычный вид. Введённое, если его не записали, пропадает.
    fn end_edit(&mut self, grid: NodeId) {
        let Some(edit) = self.grid_mut(grid).and_then(|g| g.edit.take()) else { return };
        if !self.exists(edit.cell) {
            return;
        }
        let column = self.columns(grid)[edit.column];
        let old = self.get(edit.cell, p::Content);
        self.fill_cell(edit.cell, column, grid);
        if let Value::Node(old) = old {
            if let Some(parent) = self.node(old).and_then(|n| n.parent).filter(|&q| self.exists(q)) {
                self[parent].children.retain(|&n| n != old);
            }
            self.destroy(old);
        }
        self.put(edit.cell, p::IsEditing, Level::Local, Value::Bool(false), None);
        self.layout_dirty = true;
    }

    /// Клавиши правки ячейки; `true` — поле ввода их не увидит.
    pub(crate) fn edit_cell_key(&mut self, editor: NodeId, key: Option<Key>) -> bool {
        let Some(grid) = self.editing_grid(editor) else { return false };
        match key {
            Some(Key::Enter | Key::Tab) => {
                if let Some(edit) = self.grid_mut(grid).and_then(|g| g.edit.as_mut()) {
                    edit.after = key;
                }
                self.flush_on_lost_focus(editor);
            }
            Some(Key::Escape) => {
                self.end_edit(grid);
                self.focus(grid, true);
            }
            _ => return false,
        }
        true
    }

    fn editing_grid(&self, editor: NodeId) -> Option<NodeId> {
        self.grid_of(editor)
            .filter(|&g| self.grid(g).and_then(|g| g.edit).is_some_and(|e| e.editor == editor))
    }

    /// Модель приняла или отвергла значение из ячейки.
    pub(crate) fn finish_edit(&mut self, editor: NodeId, stored: bool) {
        if !self.exists(editor) {
            return;
        }
        let Some(grid) = self.editing_grid(editor) else { return };
        let focused = self.input.focus == Some(editor);
        if !stored && focused {
            // Поле остаётся открытым и показывает ошибку.
            if let Some(edit) = self.grid_mut(grid).and_then(|g| g.edit.as_mut()) {
                edit.after = None;
            }
            return;
        }
        let after = self.grid(grid).and_then(|g| g.edit).and_then(|e| e.after);
        self.end_edit(grid);
        if focused {
            self.focus(grid, true);
        }
        if stored {
            self.notify(Event::CellEditEnded, grid);
        }
        match after {
            Some(Key::Enter) => self.move_row(grid, 1.0),
            Some(Key::Tab) => self.step_column(grid, !self.input.modifiers.shift),
            _ => {}
        }
    }

    // ---- клавиши ----

    fn step_column(&mut self, grid: NodeId, forward: bool) {
        let count = self.columns(grid).len();
        if let Some(g) = self.grid_mut(grid) {
            g.current = if forward { (g.current + 1).min(count.max(1) - 1) } else { g.current.saturating_sub(1) };
        }
        self.mark_current(grid);
        let index = self.number(grid, p::SelectedIndex);
        let current = self.grid(grid).map_or(0, |g| g.current);
        if index >= 0.0
            && let Some(row) = self.made_row(grid, index as usize)
            && let Some(&cell) = self.cells_of(row).get(current)
        {
            self.reveal(cell);
        }
    }

    /// Сдвигает выбор на столько строк экрана.
    fn move_row(&mut self, grid: NodeId, by: f32) {
        let count = self.item_count(grid);
        if count == 0 {
            return;
        }
        let now = self.number(grid, p::SelectedIndex);
        let now = if now < 0.0 { -1.0 } else { self.view_index(grid, now as usize) as f32 };
        let view = (now + by).clamp(0.0, count as f32 - 1.0) as usize;
        let source = self.source_index(grid, view);
        self.step_select(grid, source);
        self.scroll_to_row(grid, source);
    }

    pub(crate) fn grid_key(&mut self, grid: NodeId, key: Option<Key>, name: &str) {
        let page = 8.0;
        let command = self.input.modifiers.command;
        match (key, name) {
            (Some(Key::SelectAll), _) => self.select_everything(grid),
            (Some(Key::Up), _) => self.move_row(grid, -1.0),
            (Some(Key::Down), _) => self.move_row(grid, 1.0),
            (_, "PageUp") => self.move_row(grid, -page),
            (_, "PageDown") => self.move_row(grid, page),
            (Some(Key::Home), _) if command => self.move_row(grid, f32::NEG_INFINITY),
            (Some(Key::End), _) if command => self.move_row(grid, f32::INFINITY),
            (Some(Key::Home), _) => {
                self.grid_mut(grid).expect("это таблица").current = 1;
                self.step_column(grid, false);
            }
            (Some(Key::End), _) => {
                self.grid_mut(grid).expect("это таблица").current = usize::MAX - 1;
                self.step_column(grid, true);
            }
            (Some(Key::Left), _) => self.step_column(grid, false),
            (Some(Key::Right), _) => self.step_column(grid, true),
            (Some(Key::Enter), _) | (_, "F2") => {
                self.begin_edit(grid, None);
            }
            (Some(Key::Space), _) => self.toggle_cell(grid),
            _ => {}
        }
    }

    /// Пробел переключает галочку текущей ячейки.
    fn toggle_cell(&mut self, grid: NodeId) {
        let index = self.number(grid, p::SelectedIndex);
        let Some(current) = self.grid(grid).map(|g| g.current).filter(|_| index >= 0.0) else { return };
        let Some(&column) = self.columns(grid).get(current) else { return };
        if self[column].ty != T::DataGridCheckBoxColumn || self.is_read_only(grid, column) {
            return;
        }
        if let Some(row) = self.made_row(grid, index as usize)
            && let Some(&cell) = self.cells_of(row).get(current)
            && let Value::Node(check) = self.get(cell, p::Content)
        {
            self.click(check);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_ordered_by_meaning() {
        let mut all: Vec<Data> = vec!["б".into(), 10.into(), "А".into(), 9.into(), Data::Null, true.into()];
        all.sort_by(compare);
        assert_eq!(all, [Data::Null, true.into(), 9.into(), 10.into(), "А".into(), "б".into()]);
    }
}
