//! Компоновка в два прохода, как в WPF: `measure` спрашивает размеры, `arrange` раздаёт места.

use std::rc::Rc;

use rustxaml_markup::{
    schema::{Event, T, p},
    value::GridLength,
};
use rustxaml_render::{Rect, TextAlignment, TextStyle};

use crate::{
    controls::{Scroll, State},
    events::Details,
    tree::{NodeId, Tree},
    value::Value,
};

type Size = (f32, f32);

const INF: f32 = f32::INFINITY;
/// Сколько строк списка создаётся за краями видимого.
const SPARE_ROWS: usize = 2;
/// Высота строки, пока ни одна не показана.
const ROW_GUESS: f32 = 36.0;

/// Кладёт размер вдоль направления панели.
fn along(vertical: bool, main: f32, cross: f32) -> Size {
    if vertical { (cross, main) } else { (main, cross) }
}

fn split(vertical: bool, size: Size) -> Size {
    if vertical { (size.1, size.0) } else { size }
}

/// Одна ось таблицы.
struct Axis {
    lengths: Vec<GridLength>,
    sizes: Vec<f32>,
    spacing: f32,
}

impl Axis {
    fn new(value: &Value, spacing: f32) -> Self {
        let mut lengths = match value {
            Value::GridLengths(l) => l.to_vec(),
            _ => Vec::new(),
        };
        if lengths.is_empty() {
            lengths.push(GridLength::Star(1.0));
        }
        let sizes = lengths
            .iter()
            .map(|l| match l {
                GridLength::Pixels(v) => *v,
                _ => 0.0,
            })
            .collect();
        Self { lengths, sizes, spacing: spacing.max(0.0) }
    }

    /// Занятые ячейки с учётом границ таблицы.
    fn cells(&self, start: f32, span: f32) -> std::ops::Range<usize> {
        let last = self.lengths.len() - 1;
        let start = (start.max(0.0) as usize).min(last);
        start..(start + span.max(1.0) as usize).min(last + 1)
    }

    fn has(&self, cells: &std::ops::Range<usize>, what: fn(&GridLength) -> bool) -> bool {
        self.lengths[cells.clone()].iter().any(what)
    }

    fn gaps(&self, count: usize) -> f32 {
        self.spacing * count.saturating_sub(1) as f32
    }

    fn total(&self) -> f32 {
        self.sizes.iter().sum::<f32>() + self.gaps(self.sizes.len())
    }

    fn span(&self, cells: &std::ops::Range<usize>) -> f32 {
        self.sizes[cells.clone()].iter().sum::<f32>() + self.gaps(cells.len())
    }

    fn offset(&self, cell: usize) -> f32 {
        self.sizes[..cell].iter().sum::<f32>() + self.spacing * cell as f32
    }

    /// Растягивает `Auto` под содержимое.
    fn fit(&mut self, cells: std::ops::Range<usize>, wanted: f32) {
        let missing = wanted - self.span(&cells);
        if missing <= 0.0 {
            return;
        }
        let auto: Vec<usize> =
            cells.filter(|&i| matches!(self.lengths[i], GridLength::Auto)).collect();
        for &i in &auto {
            self.sizes[i] += missing / auto.len() as f32;
        }
    }

    /// Делит остаток между `*`.
    fn share(&mut self, available: f32) {
        let is_star = |l: &GridLength| matches!(l, GridLength::Star(_));
        let fixed: f32 = (self.lengths.iter().zip(&self.sizes))
            .filter(|(l, _)| !is_star(l))
            .map(|(_, s)| s)
            .sum::<f32>()
            + self.gaps(self.lengths.len());
        let shares: f32 = self
            .lengths
            .iter()
            .map(|l| if let GridLength::Star(v) = l { *v } else { 0.0 })
            .sum();
        let rest = (available - fixed).max(0.0);
        for (l, s) in self.lengths.iter().zip(&mut self.sizes) {
            if let GridLength::Star(v) = l {
                *s = if shares > 0.0 { rest * v / shares } else { 0.0 };
            }
        }
    }
}

/// Элемент таблицы и его ячейки.
struct Cell {
    id: NodeId,
    rows: std::ops::Range<usize>,
    columns: std::ops::Range<usize>,
}

impl Tree {
    fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round() / self.scale
    }

    /// Вверх до точки экрана: иначе последняя буква не помещается.
    fn snap_up(&self, v: f32) -> f32 {
        ((v * self.scale) - 0.01).ceil() / self.scale
    }

    /// Раскладывает всё окно.
    pub fn layout(&mut self) {
        let Some(root) = self.root else { return };
        let soft = std::mem::take(&mut self.soft);
        if !self.layout_dirty && !soft.is_empty() {
            self.paint_dirty = true;
            self.softly = true;
            for id in soft {
                self.soft_layout(id);
            }
            self.softly = false;
            if !self.layout_dirty {
                return;
            }
        }
        // Списки узнают высоту строк по ходу и могут попросить ещё один проход.
        for _ in 0..4 {
            self.layout_dirty = false;
            self.pass += 1;
            self.measure(root, self.size);
            self.arrange(root, Rect::new(0.0, 0.0, self.size.0, self.size.1));
            for popup in self.popups.clone() {
                // Элемент, у которого открыто меню или подсказка, мог исчезнуть.
                if self.node(popup).and_then(|n| n.parent).is_some_and(|q| !self.exists(q)) {
                    self.destroy(popup);
                    continue;
                }
                self.place_popup(popup);
            }
            if !self.layout_dirty {
                break;
            }
        }
        self.layout_dirty = false;
        self.paint_dirty = true;
    }

    /// Содержимое элемента сменилось: измеряет его заново под те же места, что ему давали, и
    /// поднимается, пока ответы меняются. Первый внешний элемент, который просит столько же,
    /// заново расставляет своё содержимое - остального окна перемена не касается.
    fn soft_layout(&mut self, leaf: NodeId) {
        if self.layout_dirty || !self.exists(leaf) || self.is_hidden(leaf) {
            return;
        }
        let mut id = leaf;
        loop {
            // Последняя раскладка его не касалась (невыбранная вкладка): показ разложит.
            if self[id].pass != self.pass {
                return;
            }
            if self[id].measured.is_empty() {
                self.layout_dirty = true;
                return;
            }
            let desired = self[id].desired;
            let old = std::mem::take(&mut self[id].measured);
            let mut same = true;
            for (given, wanted) in old {
                self.again = true;
                same &= self.measure(id, given) == wanted;
            }
            if self.layout_dirty {
                return;
            }
            let parent = self[id].parent.filter(|&q| self.exists(q));
            if same || parent.is_none() {
                if same {
                    self[id].desired = desired;
                }
                self.arrange_inside(id);
                return;
            }
            let parent = parent.expect("проверено выше");
            // Всплывающее ставится рядом с владельцем: это считает полная раскладка.
            if self[parent].ty == T::Popup {
                self.layout_dirty = true;
                return;
            }
            id = parent;
        }
    }

    /// Размер, который окно попросило бы под своё содержимое.
    pub fn wanted_size(&mut self, most: Size) -> Size {
        let Some(root) = self.root else { return most };
        self.pass += 1;
        let given = self.insets(root);
        let size = self.measure_content(root, most);
        (size.0 + given[0] + given[2], size.1 + given[1] + given[3])
    }

    /// Отступ и рамка, внутри которых стоит содержимое.
    fn insets(&self, id: NodeId) -> [f32; 4] {
        let ty = self[id].ty;
        if ty == T::TextBlock {
            return self.sides(id, p::Padding);
        }
        if !self.is_box(id) {
            return [0.0; 4];
        }
        let (a, b) = (self.sides(id, p::Padding), self.sides(id, p::BorderThickness));
        std::array::from_fn(|i| a[i] + b[i])
    }

    /// Спрашивает, сколько места нужно элементу вместе с `Margin`.
    pub fn measure(&mut self, id: NodeId, available: Size) -> Size {
        let again = std::mem::take(&mut self.again);
        if self[id].pass != self.pass {
            self[id].pass = self.pass;
            self[id].measured.clear();
        }
        if let Some(known) = self[id].measured.iter().find(|m| m.0 == available) {
            let desired = known.1;
            self[id].desired = desired;
            return desired;
        }
        // Частичная раскладка только повторяет прежние вопросы. Новый - места поменялись
        // (строка стала выше): их верный порядок знает лишь полная.
        if self.softly && !again {
            self.layout_dirty = true;
        }
        self[id].stale = true;
        if self.option(id, p::Visibility) == 1 {
            self[id].desired = (0.0, 0.0);
            self[id].measured.push((available, (0.0, 0.0)));
            return (0.0, 0.0);
        }
        let m = self.sides(id, p::Margin);
        let outer = (m[0] + m[2], m[1] + m[3]);
        let limits = self.limits(id);
        let inner = |given: f32, outer: f32, (min, fixed, max): (f32, f32, f32)| {
            let given = (given - outer).max(0.0);
            if fixed.is_nan() { given.min(max).max(min) } else { fixed.min(max).max(min) }
        };
        let given = (inner(available.0, outer.0, limits.0), inner(available.1, outer.1, limits.1));
        let i = self.insets(id);
        let pad = (i[0] + i[2], i[1] + i[3]);
        let content = self.measure_content(id, ((given.0 - pad.0).max(0.0), (given.1 - pad.1).max(0.0)));
        let wanted = |content: f32, (min, fixed, max): (f32, f32, f32)| {
            if fixed.is_nan() { content.min(max).max(min) } else { fixed.min(max).max(min) }
        };
        let size = (
            self.snap_up(wanted(content.0 + pad.0, limits.0)) + outer.0,
            self.snap_up(wanted(content.1 + pad.1, limits.1)) + outer.1,
        );
        // Элемент не просит больше, чем есть: остальное обрежется.
        let desired = (size.0.min(available.0).max(0.0), size.1.min(available.1).max(0.0));
        self[id].desired = desired;
        self[id].measured.push((available, desired));
        desired
    }

    /// Наименьший, заданный и наибольший размер по каждой оси.
    fn limits(&self, id: NodeId) -> ((f32, f32, f32), (f32, f32, f32)) {
        // Размер окна задаёт система.
        let window = self[id].ty == T::Window;
        let get = |prop| if window { f32::NAN } else { self.number(id, prop) };
        let or = |v: f32, d: f32| if v.is_nan() { d } else { v };
        (
            (or(get(p::MinWidth), 0.0), get(p::Width), or(get(p::MaxWidth), INF)),
            (or(get(p::MinHeight), 0.0), get(p::Height), or(get(p::MaxHeight), INF)),
        )
    }

    fn measure_content(&mut self, id: NodeId, given: Size) -> Size {
        let children = self[id].children.clone();
        match self[id].ty {
            T::StackPanel => {
                let vertical = self.option(id, p::Orientation) == 0;
                let spacing = self.number(id, p::Spacing);
                let cross = split(vertical, given).1;
                let (mut main, mut widest, mut count) = (0.0, 0.0f32, 0);
                for child in children {
                    let size = split(vertical, self.measure(child, along(vertical, INF, cross)));
                    if self.option(child, p::Visibility) == 1 {
                        continue;
                    }
                    main += size.0;
                    widest = widest.max(size.1);
                    count += 1;
                }
                along(vertical, main + spacing * (count as f32 - 1.0).max(0.0), widest)
            }
            T::Grid => self.measure_grid(id, given),
            T::DockPanel => {
                let (mut used, mut size) = ((0.0f32, 0.0f32), (0.0f32, 0.0f32));
                for child in children {
                    let left = ((given.0 - used.0).max(0.0), (given.1 - used.1).max(0.0));
                    let wanted = self.measure(child, left);
                    size = (size.0.max(used.0 + wanted.0), size.1.max(used.1 + wanted.1));
                    if matches!(self.option(child, p::DockPanelDock), 0 | 2) {
                        used.0 += wanted.0;
                    } else {
                        used.1 += wanted.1;
                    }
                }
                size
            }
            T::WrapPanel => {
                let lines = self.wrap_lines(id, given, true);
                let vertical = self.option(id, p::Orientation) == 0;
                let spacing = self.number(id, p::Spacing);
                let main = lines.iter().map(|l| l.1).fold(0.0, f32::max);
                let cross: f32 = lines.iter().map(|l| l.2).sum();
                along(vertical, main, cross + spacing * (lines.len() as f32 - 1.0).max(0.0))
            }
            T::Canvas => {
                for child in children {
                    self.measure(child, (INF, INF));
                }
                (0.0, 0.0)
            }
            T::Track => {
                let mut size = (0.0f32, 0.0f32);
                for child in children {
                    let s = self.measure(child, given);
                    size = (size.0.max(s.0), size.1.max(s.1));
                }
                let vertical = self.option(id, p::Orientation) == 0 && self.is_set(id, p::Orientation);
                // Вдоль дорожки занимает всё, что дали.
                let main = split(vertical, given).0;
                along(vertical, if main.is_finite() { main } else { 100.0 }, split(vertical, size).1)
            }
            T::TextBlock => self.measure_text(id, given.0),
            T::TextPresenter => self.measure_editor(id, given),
            T::Image => {
                let Some(image) = self.image(id) else { return (0.0, 0.0) };
                let size = image.size();
                self.stretched(id, (size.0 as f32, size.1 as f32), given)
            }
            T::Path => {
                let Some(path) = self.path(id) else { return (0.0, 0.0) };
                let b = path.bounds();
                match self.path_stretch(id) {
                    0 => (b.x + b.width, b.y + b.height),
                    _ => self.stretched(id, (b.width, b.height), given),
                }
            }
            T::ScrollViewer => self.measure_scroll(id, given),
            T::ItemsPresenter => self.measure_rows(id, given),
            T::DataGridColumnHeadersPresenter => self.measure_headers(id, given),
            T::DataGridCellsPresenter => self.measure_cells(id, given),
            T::UniformGrid => {
                let (rows, columns) = self.uniform(id);
                let cell = (given.0 / columns as f32, given.1 / rows as f32);
                let mut size = (0.0f32, 0.0f32);
                for child in children {
                    let s = self.measure(child, cell);
                    size = (size.0.max(s.0), size.1.max(s.1));
                }
                (size.0 * columns as f32, size.1 * rows as f32)
            }
            T::Viewbox => {
                let Some(&child) = children.first() else { return (0.0, 0.0) };
                let natural = self.measure(child, (INF, INF));
                self.stretched(id, natural, given)
            }
            T::Popup | T::Rectangle | T::Ellipse | T::Chart => (0.0, 0.0),
            _ => {
                let mut size = (0.0f32, 0.0f32);
                for child in children {
                    let s = self.measure(child, given);
                    size = (size.0.max(s.0), size.1.max(s.1));
                }
                size
            }
        }
    }

    /// Контур по умолчанию рисуется как есть, а картинка вписывается.
    pub(crate) fn path_stretch(&self, id: NodeId) -> u8 {
        if self.is_set(id, p::Stretch) { self.option(id, p::Stretch) } else { 0 }
    }

    /// Размер картинки в данном месте.
    pub(crate) fn stretched(&self, id: NodeId, size: Size, given: Size) -> Size {
        if size.0 <= 0.0 || size.1 <= 0.0 {
            return (0.0, 0.0);
        }
        let k = (given.0 / size.0, given.1 / size.1);
        let k = match self.option(id, p::Stretch) {
            0 => (1.0, 1.0),
            1 => k,
            2 => (k.0.min(k.1), k.0.min(k.1)),
            _ => {
                let most = if k.0.is_infinite() || k.1.is_infinite() { k.0.min(k.1) } else { k.0.max(k.1) };
                (most, most)
            }
        };
        let or_own = |v: f32| if v.is_finite() { v } else { 1.0 };
        (size.0 * or_own(k.0), size.1 * or_own(k.1))
    }

    // ---- текст ----

    pub(crate) fn text_style(&self, id: NodeId) -> TextStyle {
        let line = self.number(id, p::LineHeight);
        TextStyle {
            family: self.text(id, p::FontFamily).to_string(),
            size: self.number(id, p::FontSize),
            weight: self.number(id, p::FontWeight) as u16,
            italic: self.option(id, p::FontStyle) == 1,
            line_height: (!line.is_nan()).then_some(line),
            wrap: self.option(id, p::TextWrapping) == 1,
            ellipsis: self.option(id, p::TextTrimming) == 1,
            align: match self.option(id, p::TextAlignment) {
                1 => TextAlignment::Center,
                2 => TextAlignment::Right,
                _ => TextAlignment::Left,
            },
        }
    }

    fn measure_text(&mut self, id: NodeId, width: f32) -> Size {
        let style = self.text_style(id);
        let (text, spans, pieces) = if self[id].children.is_empty() {
            (self.text(id, p::Text), Vec::new(), Vec::new())
        } else {
            self.inline_spans(id)
        };
        let limit = (width.is_finite() && (style.wrap || style.ellipsis)).then_some(width);
        let wanted = (text, style, limit, spans);
        if let State::Text { layout: Some(layout), key: Some(key), .. } = &self[id].state
            && *key == wanted
        {
            return (layout.width, layout.height);
        }
        // Строка поместилась целиком и помещается в новое место - это та же раскладка:
        // место влияет только на многоточие и перенос.
        if let State::Text { layout: Some(layout), key: Some(key), .. } = &self[id].state
            && (&key.0, &key.1, &key.3) == (&wanted.0, &wanted.1, &wanted.3)
            && layout.lines.len() == 1
            && key.2.is_none_or(|w| layout.width + wanted.1.size * 2.0 < w)
            && limit.is_none_or(|w| layout.width <= w)
        {
            return (layout.width, layout.height);
        }
        let layout = self.engine.borrow_mut().layout_spans(&wanted.0, &wanted.1, &wanted.3, limit);
        let size = (layout.width, layout.height);
        self[id].state = State::Text { layout: Some(Rc::new(layout)), key: Some(wanted), pieces };
        size
    }

    // ---- таблица ----

    fn grid_cells(&self, id: NodeId, rows: &Axis, columns: &Axis) -> Vec<Cell> {
        self[id]
            .children
            .iter()
            .map(|&child| Cell {
                id: child,
                rows: rows.cells(self.number(child, p::GridRow), self.number(child, p::GridRowSpan)),
                columns: columns
                    .cells(self.number(child, p::GridColumn), self.number(child, p::GridColumnSpan)),
            })
            .collect()
    }

    fn axes(&self, id: NodeId) -> (Axis, Axis) {
        (
            Axis::new(&self.get(id, p::RowDefinitions), self.number(id, p::RowSpacing)),
            Axis::new(&self.get(id, p::ColumnDefinitions), self.number(id, p::ColumnSpacing)),
        )
    }

    /// Считает размеры строк и столбцов для данного места.
    fn solve_grid(&mut self, id: NodeId, given: Size) -> (Axis, Axis) {
        let (mut rows, mut columns) = self.axes(id);
        let cells = self.grid_cells(id, &rows, &columns);
        let is_auto: fn(&GridLength) -> bool = |l| matches!(l, GridLength::Auto);
        let is_star: fn(&GridLength) -> bool = |l| matches!(l, GridLength::Star(_));

        // Столбцы Auto — по содержимому, `*` делят остаток.
        for cell in &cells {
            if columns.has(&cell.columns, is_auto) && !columns.has(&cell.columns, is_star) {
                let size = self.measure(cell.id, (INF, INF));
                columns.fit(cell.columns.clone(), size.0);
            }
        }
        if given.0.is_finite() {
            // Auto не вытесняют друг друга за край таблицы.
            columns.share(given.0);
        } else {
            self.stars_by_content(&mut columns, &cells, true);
        }

        for cell in &cells {
            if !rows.has(&cell.rows, is_star) {
                let auto = rows.has(&cell.rows, is_auto);
                let height = if auto { INF } else { rows.span(&cell.rows) };
                let size = self.measure(cell.id, (columns.span(&cell.columns), height));
                rows.fit(cell.rows.clone(), size.1);
            }
        }
        if given.1.is_finite() {
            rows.share(given.1);
        } else {
            for cell in &cells {
                if rows.has(&cell.rows, is_star) {
                    self.measure(cell.id, (columns.span(&cell.columns), INF));
                }
            }
            self.stars_by_content(&mut rows, &cells, false);
        }
        for cell in &cells {
            self.measure(cell.id, (columns.span(&cell.columns), rows.span(&cell.rows)));
        }
        (rows, columns)
    }

    /// Места не ограничено: доли `*` подбираются под самое большое содержимое.
    fn stars_by_content(&mut self, axis: &mut Axis, cells: &[Cell], horizontal: bool) {
        let mut unit = 0.0f32;
        for cell in cells {
            let range = if horizontal { &cell.columns } else { &cell.rows };
            let shares: f32 = axis.lengths[range.clone()]
                .iter()
                .map(|l| if let GridLength::Star(v) = l { *v } else { 0.0 })
                .sum();
            if shares <= 0.0 {
                continue;
            }
            let wanted = if horizontal { self.measure(cell.id, (INF, INF)).0 } else { self[cell.id].desired.1 };
            unit = unit.max((wanted - axis.span(range)) / shares);
        }
        for (l, s) in axis.lengths.iter().zip(&mut axis.sizes) {
            if let GridLength::Star(v) = l {
                *s = unit.max(0.0) * v;
            }
        }
    }

    /// Место внутри рамки и отступа, в координатах окна.
    pub(crate) fn content_rect(&self, id: NodeId) -> [f32; 4] {
        let (r, i) = (self.window_rect(id), self.insets(id));
        [r.x + i[0], r.y + i[1], (r.width - i[0] - i[2]).max(0.0), (r.height - i[1] - i[3]).max(0.0)]
    }

    /// Начало и длина строк и столбцов таблицы в координатах окна.
    pub(crate) fn grid_lines(&mut self, id: NodeId) -> (Vec<[f32; 2]>, Vec<[f32; 2]>) {
        let c = self.content_rect(id);
        let (rows, columns) = self.solve_grid(id, (c[2], c[3]));
        let lines = |axis: &Axis, from: f32| {
            (0..axis.sizes.len()).map(|i| [from + axis.offset(i), axis.sizes[i]]).collect()
        };
        (lines(&rows, c[1]), lines(&columns, c[0]))
    }

    /// Есть ли здесь или глубже элемент из разметки этого файла.
    pub(crate) fn has_origin_inside(&self, id: NodeId, file: usize) -> bool {
        self.subtree(id).into_iter().any(|n| self.node(n).is_some_and(|n| n.origin.is_some_and(|o| o.0 == file)))
    }

    fn measure_grid(&mut self, id: NodeId, given: Size) -> Size {
        let (rows, columns) = self.solve_grid(id, given);
        // Доли `*` сами места не просят: таблица растянется, если её попросят.
        let cells = self.grid_cells(id, &rows, &columns);
        let need = |axis: &Axis, horizontal: bool, tree: &Tree| {
            let mut own = Axis { lengths: axis.lengths.clone(), sizes: axis.sizes.clone(), spacing: axis.spacing };
            for (l, s) in own.lengths.iter().zip(&mut own.sizes) {
                if matches!(l, GridLength::Star(_)) {
                    *s = 0.0;
                }
            }
            for cell in &cells {
                let range = if horizontal { &cell.columns } else { &cell.rows };
                let desired = tree[cell.id].desired;
                let missing = if horizontal { desired.0 } else { desired.1 } - own.span(range);
                let stars: Vec<usize> =
                    range.clone().filter(|&i| matches!(own.lengths[i], GridLength::Star(_))).collect();
                for &i in &stars {
                    own.sizes[i] += (missing / stars.len() as f32).max(0.0);
                }
            }
            own.total()
        };
        // Без ограничения доли уже подобраны под содержимое и должны сохраниться.
        (
            if given.0.is_finite() { need(&columns, true, self) } else { columns.total() },
            if given.1.is_finite() { need(&rows, false, self) } else { rows.total() },
        )
    }

    /// Число строк и столбцов в таблице одинаковых ячеек.
    fn uniform(&self, id: NodeId) -> (usize, usize) {
        let count = self[id].children.iter().filter(|&&n| self.option(n, p::Visibility) != 1).count().max(1);
        let (rows, columns) = (self.number(id, p::UniformRows) as usize, self.number(id, p::UniformColumns) as usize);
        match (rows, columns) {
            (0, 0) => {
                let side = (count as f32).sqrt().ceil() as usize;
                (count.div_ceil(side), side)
            }
            (0, c) => (count.div_ceil(c), c),
            (r, 0) => (r, count.div_ceil(r)),
            both => both,
        }
    }

    /// Строки `WrapPanel`: номера детей, длина и толщина каждой.
    fn wrap_lines(&mut self, id: NodeId, given: Size, measure: bool) -> Vec<(Vec<NodeId>, f32, f32)> {
        let vertical = self.option(id, p::Orientation) == 0 && self.is_set(id, p::Orientation);
        let spacing = self.number(id, p::Spacing);
        let fixed = (self.number(id, p::ItemWidth), self.number(id, p::ItemHeight));
        let limit = split(vertical, given).0;
        let mut lines: Vec<(Vec<NodeId>, f32, f32)> = Vec::new();
        for child in self[id].children.clone() {
            let space = (
                if fixed.0.is_nan() { given.0 } else { fixed.0 },
                if fixed.1.is_nan() { given.1 } else { fixed.1 },
            );
            let mut size = if measure { self.measure(child, space) } else { self[child].desired };
            if self.option(child, p::Visibility) == 1 {
                continue;
            }
            if !fixed.0.is_nan() {
                size.0 = fixed.0;
            }
            if !fixed.1.is_nan() {
                size.1 = fixed.1;
            }
            let (main, cross) = split(vertical, size);
            match lines.last_mut() {
                Some(line) if line.1 + spacing + main <= limit + 0.01 => {
                    line.0.push(child);
                    line.1 += spacing + main;
                    line.2 = line.2.max(cross);
                }
                _ => lines.push((vec![child], main, cross)),
            }
        }
        lines
    }

    // ---- прокрутка и списки ----

    fn measure_scroll(&mut self, id: NodeId, given: Size) -> Size {
        // Disabled — содержимое ограничено видимым местом, остальные дают ему любое.
        let free = (
            self.option(id, p::HorizontalScrollBarVisibility) != 3,
            self.option(id, p::VerticalScrollBarVisibility) != 3,
        );
        if let Some(scroll) = self.scroll_mut(id) {
            scroll.viewport = given;
        }
        let space = (if free.0 { INF } else { given.0 }, if free.1 { INF } else { given.1 });
        let mut size = (0.0f32, 0.0f32);
        for child in self[id].children.clone() {
            let s = self.measure(child, space);
            size = (size.0.max(s.0), size.1.max(s.1));
        }
        (size.0.min(given.0), size.1.min(given.1))
    }

    /// Прокручиваемая область вокруг списка и её видимая часть.
    fn viewport_of(&self, id: NodeId) -> Option<(f32, f32)> {
        // Ветки дерева вложены друг в друга, а меню короткое: у них создаются все строки.
        let owner = self[id].scope.templated.filter(|&o| self.exists(o))?;
        if matches!(self[owner].ty, T::TreeView | T::TreeViewItem | T::Menu | T::ContextMenu | T::MenuItem) {
            return None;
        }
        let scroll = self.ancestors(id).skip(1).find_map(|n| self.scroll(n).map(|_| n))?;
        let s = self.scroll(scroll)?;
        (s.viewport.1.is_finite() && self.option(scroll, p::VerticalScrollBarVisibility) != 3)
            .then_some((s.y, s.viewport.1))
    }

    fn measure_rows(&mut self, id: NodeId, given: Size) -> Size {
        let Some(owner) = self[id].scope.templated.filter(|&o| self.exists(o)) else {
            return (0.0, 0.0);
        };
        let count = self.view_count(owner);
        if let Value::Template(template) = self.get(owner, p::ItemsPanel) {
            return self.measure_panel_rows(id, owner, count, &template, given);
        }
        self.rows_mut(id).heights.resize(count, f32::NAN);

        // Видимые строки; без прокрутки нужны все.
        let known: Vec<f32> =
            self.rows(id).map(|r| r.heights.iter().copied().filter(|h| !h.is_nan()).collect()).unwrap_or_default();
        let guess =
            if known.is_empty() { ROW_GUESS } else { known.iter().sum::<f32>() / known.len() as f32 };
        let (first, last) = match self.viewport_of(id) {
            Some((top, height)) => {
                let heights = &self.rows(id).expect("это ItemsPresenter").heights;
                let (mut y, mut first, mut last) = (0.0, None, 0);
                for (i, h) in heights.iter().enumerate() {
                    let h = if h.is_nan() { guess } else { *h };
                    if first.is_none() && y + h > top {
                        first = Some(i);
                    }
                    if y > top + height {
                        break;
                    }
                    last = i + 1;
                    y += h;
                }
                (first.unwrap_or(0).saturating_sub(SPARE_ROWS), (last + SPARE_ROWS).min(count))
            }
            None => (0, count),
        };

        let rows = self.rows_mut(id);
        let focus_kept = std::mem::take(&mut rows.made);
        let focus = self.input.focus;
        let mut made = Vec::new();
        for (index, row) in focus_kept {
            // Строка с фокусом остаётся, даже если её прокрутили: иначе клавиши потеряются.
            let focused = focus.is_some_and(|f| self.exists(f) && self.is_inside(f, row));
            if index < count && ((first..last).contains(&index) || focused) {
                made.push((index, row));
            } else {
                self.remove_row(id, row);
            }
        }
        for index in first..last {
            if !made.iter().any(|r| r.0 == index) {
                let row = self.make_row(owner, id, index);
                self[id].children.push(row);
                made.push((index, row));
            }
        }
        made.sort_by_key(|r| r.0);
        let mut width = 0.0f32;
        for (index, row) in made.clone() {
            let size = self.measure(row, (given.0, INF));
            width = width.max(size.0);
            let old = std::mem::replace(&mut self.rows_mut(id).heights[index], size.1);
            if old.is_nan() && (size.1 - guess).abs() > 0.5 {
                self.layout_dirty = true; // догадка о высоте не подтвердилась
            }
        }
        self.rows_mut(id).made = made;
        // Порядок детей — порядок строк: от него зависит Tab.
        let order: Vec<NodeId> = self.rows(id).map(|r| r.made.iter().map(|r| r.1).collect()).unwrap_or_default();
        self[id].children = order;
        let heights = &self.rows(id).expect("это ItemsPresenter").heights;
        let height = heights.iter().map(|h| if h.is_nan() { guess } else { *h }).sum();
        (width, height)
    }

    /// Строки в панели из `ItemsPanel`: создаются все.
    fn measure_panel_rows(
        &mut self,
        id: NodeId,
        owner: NodeId,
        count: usize,
        template: &Rc<rustxaml_markup::document::Template>,
        given: Size,
    ) -> Size {
        let panel = match self.rows(id).and_then(|r| r.panel) {
            Some(panel) => panel,
            None => {
                let scope = self[id].scope;
                let panel = self.instantiate(&template.root, Some(id), scope);
                self[id].children = vec![panel];
                self.rows_mut(id).panel = Some(panel);
                panel
            }
        };
        let made = self.rows(id).map_or(0, |r| r.made.len());
        for index in made..count {
            let row = self.make_row(owner, panel, index);
            self[panel].children.push(row);
            self.rows_mut(id).made.push((index, row));
        }
        self.measure(panel, given)
    }

    /// Прокручивает так, чтобы строку было видно.
    pub fn scroll_to_row(&mut self, owner: NodeId, index: usize) {
        let Some(presenter) = self.presenter_of(owner) else { return };
        let index = self.view_index(owner, index);
        if self.rows(presenter).is_some_and(|r| r.panel.is_some()) {
            let row = self.rows(presenter).and_then(|r| r.made.iter().find(|r| r.0 == index).map(|r| r.1));
            if let Some(row) = row {
                self.reveal(row);
            }
            return;
        }
        let Some(rows) = self.rows(presenter) else { return };
        let known: Vec<f32> = rows.heights.iter().copied().filter(|h| !h.is_nan()).collect();
        let guess = if known.is_empty() { ROW_GUESS } else { known.iter().sum::<f32>() / known.len() as f32 };
        let height = |h: &f32| if h.is_nan() { guess } else { *h };
        let top: f32 = rows.heights.iter().take(index).map(height).sum();
        let own = rows.heights.get(index).map_or(guess, height);
        let Some(scroll) = self.ancestors(presenter).skip(1).find(|&n| self.scroll(n).is_some()) else { return };
        let s = self.scroll(scroll).expect("найден выше");
        let y = if top < s.y {
            top
        } else if top + own > s.y + s.viewport.1 {
            top + own - s.viewport.1
        } else {
            return;
        };
        self.scroll_by(scroll, 0.0, y - s.y);
    }

    /// Сдвигает прокрутку; `true` — было куда.
    pub fn scroll_by(&mut self, id: NodeId, x: f32, y: f32) -> bool {
        let Some(s) = self.scroll_mut(id) else { return false };
        let old = (s.x, s.y);
        s.x = (s.x + x).min(s.extent.0 - s.viewport.0).max(0.0);
        s.y = (s.y + y).min(s.extent.1 - s.viewport.1).max(0.0);
        let moved = old != (s.x, s.y);
        if moved {
            self.layout_dirty = true;
        }
        moved
    }

    // ---- места ----

    /// Ставит элемент в место `slot` внешнего элемента.
    pub fn arrange(&mut self, id: NodeId, slot: Rect) {
        if self.option(id, p::Visibility) == 1 {
            self[id].rect = Rect::new(slot.x, slot.y, 0.0, 0.0);
            return;
        }
        let m = self.sides(id, p::Margin);
        let space = (
            (slot.width - m[0] - m[2]).max(0.0),
            (slot.height - m[1] - m[3]).max(0.0),
        );
        let desired = self[id].desired;
        let wanted = ((desired.0 - m[0] - m[2]).max(0.0), (desired.1 - m[1] - m[3]).max(0.0));
        let (wide, tall) = self.limits(id);
        let place = |space: f32, wanted: f32, align: u8, (min, fixed, max): (f32, f32, f32)| {
            let stretched = align == 3 && fixed.is_nan();
            let size = if stretched { space.min(max).max(min) } else { wanted.min(space.max(min)) };
            let free = space - size;
            let offset = match align {
                0 => 0.0,
                2 => free,
                // Растянутый, но ограниченный элемент стоит по центру.
                _ => free / 2.0,
            };
            (offset.max(0.0), size)
        };
        let (x, width) = place(space.0, wanted.0, self.option(id, p::HorizontalAlignment), wide);
        let (y, height) = place(space.1, wanted.1, self.option(id, p::VerticalAlignment), tall);
        let left = self.snap(slot.x + m[0] + x);
        let top = self.snap(slot.y + m[1] + y);
        let rect = Rect::new(
            left,
            top,
            self.snap(slot.x + m[0] + x + width) - left,
            self.snap(slot.y + m[1] + y + height) - top,
        );
        let old = std::mem::replace(&mut self[id].rect, rect);
        if (old.width, old.height) != (rect.width, rect.height)
            && self[id].handlers.iter().any(|h| h.0 == Event::SizeChanged)
        {
            self.emit(Event::SizeChanged, id, Details::default());
        }
        if old.width != rect.width {
            self.resized(id, old.width, rect.width);
        }
        // Место того же размера и ничего внутри не измерялось заново: внутри всё стоит верно.
        if self.softly && !self[id].stale {
            self.layout_dirty |= (old.width, old.height) != (rect.width, rect.height);
            return;
        }
        self.arrange_inside(id);
    }

    /// Расставляет содержимое элемента, место которого уже известно.
    fn arrange_inside(&mut self, id: NodeId) {
        self[id].stale = false;
        let rect = self[id].rect;
        let i = self.insets(id);
        let content = Rect::new(
            i[0],
            i[1],
            (rect.width - i[0] - i[2]).max(0.0),
            (rect.height - i[1] - i[3]).max(0.0),
        );
        self.arrange_content(id, content);
    }

    fn arrange_content(&mut self, id: NodeId, c: Rect) {
        let children = self[id].children.clone();
        match self[id].ty {
            T::StackPanel => {
                let vertical = self.option(id, p::Orientation) == 0;
                let spacing = self.number(id, p::Spacing);
                let mut at = 0.0;
                for child in children {
                    if self.option(child, p::Visibility) == 1 {
                        continue;
                    }
                    let main = split(vertical, self[child].desired).0;
                    let slot = if vertical {
                        Rect::new(c.x, c.y + at, c.width, main)
                    } else {
                        Rect::new(c.x + at, c.y, main, c.height)
                    };
                    self.arrange(child, slot);
                    at += main + spacing;
                }
            }
            T::Grid => {
                let (rows, columns) = self.solve_grid(id, (c.width, c.height));
                for cell in self.grid_cells(id, &rows, &columns) {
                    let slot = Rect::new(
                        c.x + columns.offset(cell.columns.start),
                        c.y + rows.offset(cell.rows.start),
                        columns.span(&cell.columns),
                        rows.span(&cell.rows),
                    );
                    self.arrange(cell.id, slot);
                }
            }
            T::DockPanel => {
                let mut left = c;
                let last = children.len().saturating_sub(1);
                let fill = self.flag(id, p::LastChildFill);
                for (i, child) in children.into_iter().enumerate() {
                    if i == last && fill {
                        self.arrange(child, left);
                        break;
                    }
                    let size = self[child].desired;
                    let (w, h) = (size.0.min(left.width), size.1.min(left.height));
                    let slot = match self.option(child, p::DockPanelDock) {
                        0 => Rect::new(left.x, left.y, w, left.height),
                        1 => Rect::new(left.x, left.y, left.width, h),
                        2 => Rect::new(left.x + left.width - w, left.y, w, left.height),
                        _ => Rect::new(left.x, left.y + left.height - h, left.width, h),
                    };
                    match self.option(child, p::DockPanelDock) {
                        0 => left = Rect::new(left.x + w, left.y, left.width - w, left.height),
                        1 => left = Rect::new(left.x, left.y + h, left.width, left.height - h),
                        2 => left.width -= w,
                        _ => left.height -= h,
                    }
                    self.arrange(child, slot);
                }
            }
            T::WrapPanel => {
                let vertical = self.option(id, p::Orientation) == 0 && self.is_set(id, p::Orientation);
                let spacing = self.number(id, p::Spacing);
                let fixed = (self.number(id, p::ItemWidth), self.number(id, p::ItemHeight));
                let mut across = 0.0;
                for (line, _, thickness) in self.wrap_lines(id, (c.width, c.height), false) {
                    let mut at = 0.0;
                    for child in line {
                        let mut size = self[child].desired;
                        if !fixed.0.is_nan() {
                            size.0 = fixed.0;
                        }
                        if !fixed.1.is_nan() {
                            size.1 = fixed.1;
                        }
                        let main = split(vertical, size).0;
                        let (x, y) = along(vertical, at, across);
                        let (w, h) = along(vertical, main, thickness);
                        self.arrange(child, Rect::new(c.x + x, c.y + y, w, h));
                        at += main + spacing;
                    }
                    across += thickness + spacing;
                }
            }
            T::Canvas => {
                for child in children {
                    let size = self[child].desired;
                    let get = |prop| self.number(child, prop);
                    let at = |near: f32, far: f32, size: f32, all: f32| match (near.is_nan(), far.is_nan()) {
                        (false, _) => near,
                        (true, false) => all - far - size,
                        _ => 0.0,
                    };
                    let x = at(get(p::CanvasLeft), get(p::CanvasRight), size.0, c.width);
                    let y = at(get(p::CanvasTop), get(p::CanvasBottom), size.1, c.height);
                    self.arrange(child, Rect::new(c.x + x, c.y + y, size.0, size.1));
                }
            }
            T::Track => self.arrange_track(id, c, &children),
            T::TextBlock => {
                let style_limits = self.option(id, p::TextWrapping) == 1 || self.option(id, p::TextTrimming) == 1;
                if style_limits {
                    self.measure_text(id, c.width);
                }
            }
            T::TextPresenter => self.arrange_editor(id, c),
            T::ScrollViewer => {
                let mut extent = (0.0f32, 0.0f32);
                for &child in &children {
                    let d = self[child].desired;
                    extent = (extent.0.max(d.0), extent.1.max(d.1));
                }
                let shown = (
                    self.option(id, p::HorizontalScrollBarVisibility),
                    self.option(id, p::VerticalScrollBarVisibility),
                );
                let Some(s) = self.scroll_mut(id) else { return };
                let Scroll { extent: e, viewport, x, y, bars, .. } = s;
                *e = extent;
                *viewport = (c.width, c.height);
                *x = x.min(extent.0 - c.width).max(0.0);
                *y = y.min(extent.1 - c.height).max(0.0);
                let bar = |mode: u8, all: f32, view: f32| match mode {
                    0 => all > view + 0.5,
                    1 => true,
                    _ => false,
                };
                *bars = (bar(shown.0, extent.0, c.width), bar(shown.1, extent.1, c.height));
                let (x, y) = (*x, *y);
                for child in children {
                    let slot = Rect::new(c.x - x, c.y - y, extent.0.max(c.width), extent.1.max(c.height));
                    self.arrange(child, slot);
                }
            }
            T::ItemsPresenter => {
                let Some(rows) = self.rows(id) else { return };
                if let Some(panel) = rows.panel {
                    self.arrange(panel, c);
                    return;
                }
                let known: Vec<f32> = rows.heights.iter().copied().filter(|h| !h.is_nan()).collect();
                let guess =
                    if known.is_empty() { ROW_GUESS } else { known.iter().sum::<f32>() / known.len() as f32 };
                let mut tops = Vec::with_capacity(rows.heights.len());
                let mut y = 0.0;
                for h in &rows.heights {
                    tops.push(y);
                    y += if h.is_nan() { guess } else { *h };
                }
                let made = rows.made.clone();
                for (index, row) in made {
                    let height = self[row].desired.1;
                    self.arrange(row, Rect::new(c.x, c.y + tops[index], c.width, height));
                }
            }
            T::UniformGrid => {
                let (rows, columns) = self.uniform(id);
                let (w, h) = (c.width / columns as f32, c.height / rows as f32);
                let shown = children.into_iter().filter(|&n| self.option(n, p::Visibility) != 1).collect::<Vec<_>>();
                for (i, child) in shown.into_iter().enumerate() {
                    let (row, column) = ((i / columns) as f32, (i % columns) as f32);
                    self.arrange(child, Rect::new(c.x + column * w, c.y + row * h, w, h));
                }
            }
            T::Viewbox => {
                if let Some(&child) = children.first() {
                    let size = self.measure(child, (INF, INF));
                    self.arrange(child, Rect::new(0.0, 0.0, size.0, size.1));
                }
            }
            T::DataGridColumnHeadersPresenter => self.arrange_headers(id, c),
            T::DataGridCellsPresenter => self.arrange_cells(id, c),
            T::Popup => {}
            _ => {
                let presenter = self[id].ty == T::ContentPresenter;
                for child in children {
                    if presenter {
                        self.arrange_presented(id, child, c);
                    } else {
                        self.arrange(child, c);
                    }
                }
            }
        }
    }

    /// Содержимое по `HorizontalContentAlignment`, если шаблон его передал.
    fn arrange_presented(&mut self, id: NodeId, child: NodeId, c: Rect) {
        let size = self[child].desired;
        let place = |prop, from: f32, space: f32, wanted: f32| {
            if !self.is_set(id, prop) {
                return (from, space);
            }
            let wanted = wanted.min(space);
            match self.option(id, prop) {
                0 => (from, wanted),
                1 => (from + (space - wanted) / 2.0, wanted),
                2 => (from + space - wanted, wanted),
                _ => (from, space),
            }
        };
        let (x, w) = place(p::HorizontalContentAlignment, c.x, c.width, size.0);
        let (y, h) = place(p::VerticalContentAlignment, c.y, c.height, size.1);
        self.arrange(child, Rect::new(x, y, w, h));
    }

    /// Доля заполнения дорожки от 0 до 1.
    pub(crate) fn track_part(&self, owner: NodeId) -> f32 {
        let (min, max) = (self.number(owner, p::Minimum), self.number(owner, p::Maximum));
        if max > min { ((self.number(owner, p::Value) - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 }
    }

    fn arrange_track(&mut self, id: NodeId, c: Rect, children: &[NodeId]) {
        let owner = self[id].scope.templated.filter(|&o| self.exists(o) && self[o].ty.is(T::RangeBase));
        let part = owner.map_or(0.0, |o| self.track_part(o));
        let vertical = self.option(id, p::Orientation) == 0 && self.is_set(id, p::Orientation);
        let thumb = children.get(1).map_or((0.0, 0.0), |&t| self[t].desired);
        let (all, _) = split(vertical, (c.width, c.height));
        let own = split(vertical, thumb).0;
        let at = (all - own) * part;
        if let Some(&fill) = children.first() {
            let length = if children.len() > 1 { at + own / 2.0 } else { all * part };
            let slot = if vertical {
                Rect::new(c.x, c.y + c.height - length, c.width, length)
            } else {
                Rect::new(c.x, c.y, length, c.height)
            };
            self.arrange(fill, slot);
        }
        if let Some(&thumb_id) = children.get(1) {
            let slot = if vertical {
                Rect::new(c.x, c.y + c.height - at - own, c.width, own)
            } else {
                Rect::new(c.x + at, c.y, own, c.height)
            };
            self.arrange(thumb_id, slot);
        }
        for &other in children.iter().skip(2) {
            self.arrange(other, c);
        }
    }

    /// Всплывающее содержимое рядом с владельцем, но в пределах окна.
    fn place_popup(&mut self, id: NodeId) {
        if !self.exists(id) || self.option(id, p::Visibility) == 1 {
            return;
        }
        let Some(&child) = self[id].children.first() else { return };
        let anchor = match self[id].parent {
            Some(parent) => {
                let owner = self[id].scope.templated.filter(|&o| self.exists(o)).unwrap_or(parent);
                self.window_rect(owner)
            }
            None => Rect::default(),
        };
        let desired = self.measure(child, self.size);
        if self.option(id, p::Placement) == 6 {
            return self.arrange(child, Rect::new(0.0, 0.0, self.size.0, self.size.1));
        }
        // Выпадающий список не уже своего поля.
        let combo = self[id]
            .scope
            .templated
            .is_some_and(|o| self.exists(o) && matches!(self[o].ty, T::ComboBox | T::AutoSuggestBox));
        let width = if combo { desired.0.max(anchor.width) } else { desired.0 };
        let height = desired.1;
        let (left, bottom) = (anchor.x, anchor.y + anchor.height);
        let placement = self.option(id, p::Placement);
        let (mut x, mut y) = match placement {
            0 => (left, bottom),
            1 => (left, anchor.y - height),
            2 => (anchor.x - width, anchor.y),
            3 => (anchor.x + anchor.width, anchor.y),
            5 => (self.input.menu_at.x, self.input.menu_at.y),
            _ => (self.input.mouse.x, self.input.mouse.y + 20.0),
        };
        // Подменю у правого края открывается влево.
        if placement == 3 && x + width > self.size.0 && anchor.x - width >= 0.0 {
            x = anchor.x - width;
        }
        // Не помещается снизу — открывается сверху, и наоборот.
        if placement == 0 && y + height > self.size.1 && anchor.y - height >= 0.0 {
            y = anchor.y - height;
        }
        if placement == 1 && y < 0.0 {
            y = bottom;
        }
        x = x.min(self.size.0 - width).max(0.0);
        y = y.min(self.size.1 - height).max(0.0);
        self.arrange(child, Rect::new(x, y, width, height));
    }
}

#[cfg(test)]
mod tests {
    use crate::{Host, ViewModel, preview::{PreviewOptions, preview}, tree::NodeId};

    #[derive(Default, Clone, ViewModel)]
    struct Row {
        name: String,
        load: String,
        line: String,
    }

    #[derive(Default, ViewModel)]
    struct Model {
        title: String,
        side: String,
        hidden: String,
        rows: Vec<Row>,
    }

    const TEXT: &str = r#"<Window Width="700" Height="400" xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
      <Grid RowDefinitions="Auto,*,Auto" ColumnDefinitions="*,Auto" Margin="8">
        <StackPanel Spacing="4"><TextBlock Text="{Binding Title}" TextWrapping="Wrap"/><Button Content="A"/></StackPanel>
        <TextBlock Grid.Column="1" Text="{Binding Side}"/>
        <DataGrid Grid.Row="1" ItemsSource="{Binding Rows}">
          <DataGrid.Columns>
            <DataGridTextColumn Header="A" Binding="{Binding Name}" Width="120"/>
            <DataGridTextColumn Header="B" Binding="{Binding Load}" Width="Auto" TextAlignment="Right"/>
            <DataGridTextColumn Header="C" Binding="{Binding Name}" Width="*"/>
          </DataGrid.Columns>
        </DataGrid>
        <ScrollViewer Grid.Row="1" Grid.Column="1" Width="160"><ItemsControl ItemsSource="{Binding Rows}"><ItemsControl.ItemTemplate><DataTemplate>
          <Grid ColumnDefinitions="Auto,*"><TextBlock Text="{Binding Load}" TextWrapping="Wrap"/><Border Grid.Column="1" Height="20"><Path Data="{Binding Line}" Fill="Red" Stretch="Fill"/></Border></Grid>
        </DataTemplate></ItemsControl.ItemTemplate></ItemsControl></ScrollViewer>
        <TextBlock Grid.Row="2" Text="{Binding Hidden}" Visibility="Collapsed"/>
      </Grid></Window>"#;

    fn places(host: &Host) -> Vec<(NodeId, [f32; 6])> {
        let tree = host.tree.borrow();
        let root = tree.root.unwrap();
        tree.subtree(root)
            .into_iter()
            .filter(|&n| !tree.is_hidden(n))
            .map(|n| (n, [tree[n].rect.x, tree[n].rect.y, tree[n].rect.width, tree[n].rect.height, tree[n].desired.0, tree[n].desired.1]))
            .collect()
    }

    /// Частичная раскладка обязана дать те же места, что и полная.
    #[test]
    fn soft_layout_equals_the_full_one() {
        let words = ["", "1 %", "12,5 %", "очень длинное название строки", "WWWWWWWWWWWW", "два\nабзаца"];
        let mut seed = 7u32;
        let mut next = move |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize % n
        };
        // Все строки на экране: высота невидимых - догадка, она меняется и от полной раскладки.
        let rows = (0..8).map(|i| Row { name: format!("строка {i}"), load: "0 %".into(), line: "M0,0 L1,1 L0,1 Z".into() }).collect();
        let model = Model { rows, ..Default::default() };
        let options = PreviewOptions { model: Some(Box::new(model)), ..Default::default() };
        let mut preview = match preview("w.xaml", |p| (p == "w.xaml").then(|| TEXT.to_owned()), options) {
            Ok(p) => p,
            Err(e) => panic!("{e:?}"),
        };
        let host = &mut preview.host;
        let mut soft = 0;
        for step in 0..200 {
            for _ in 0..=next(3) {
                let word = words[next(words.len())].to_owned();
                let row = next(8);
                host.edit_model(|m| {
                    use crate::data::Seg;
                    let field = |n: &str| Seg::Field(n.into());
                    let path = match step % 6 {
                        0 => vec![field("title")],
                        1 => vec![field("side")],
                        2 => vec![field("hidden")],
                        3 => vec![field("rows"), Seg::Index(row), field("name")],
                        _ => vec![field("rows"), Seg::Index(row), field("load")],
                    };
                    assert!(m.set(&path, word.into()));
                });
            }
            let before = host.tree.borrow().pass;
            host.settle();
            soft += usize::from(host.tree.borrow().pass == before);
            let partial = places(host);
            host.tree.borrow_mut().layout_dirty = true;
            host.settle();
            for (a, b) in partial.iter().zip(places(host)) {
                assert_eq!(*a, b, "шаг {step}, {:?}", host.tree.borrow()[a.0].ty);
            }
        }
        assert!(soft > 100, "частичных раскладок {soft} из 200");
    }
}
