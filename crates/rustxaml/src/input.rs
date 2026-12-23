//! Мышь, клавиатура, фокус.

use rustforms_platform::{
    clipboard::Clipboard,
    input::{Key, Modifiers},
};
use rustxaml_markup::schema::{Event, T, p};
use rustxaml_render::{Point, Rect};

use crate::{
    events::{Action, Details},
    tree::{Level, NodeId, Scope, Tree},
    value::Value,
};

const DOUBLE_CLICK: f64 = 0.5;
const TOOLTIP_DELAY: f64 = 0.6;
const REPEAT_DELAY: f64 = 0.4;
const REPEAT_EVERY: f64 = 0.05;
/// Полоса прокрутки в покое и под мышью.
pub(crate) const BAR_THIN: f32 = 6.0;
pub(crate) const BAR_WIDE: f32 = 12.0;

/// Через сколько секунд без ввода каретка перестаёт мигать и горит ровно (чётное число фаз):
/// окно, оставленное с курсором в поле, не перерисовывается дважды в секунду.
const CARET_REST: f64 = 0.53 * 40.0;

#[derive(Default)]
pub(crate) struct InputState {
    pub mouse: Point,
    /// Элементы под мышью, от внутреннего к внешнему.
    pub hover: Vec<NodeId>,
    /// Нажатый контрол: он получает мышь до отпускания.
    pub pressed: Option<NodeId>,
    /// Что было под мышью при нажатии — для `Tapped`.
    pressed_at: Option<NodeId>,
    pub focus: Option<NodeId>,
    last_click: Option<(f64, Point, u32)>,
    /// Когда `RepeatButton` сработает снова.
    repeat_at: Option<f64>,
    /// Горит ли каретка в последнем нарисованном кадре.
    pub caret_painted: bool,
    /// Окно не активно: каретки нет, как в Windows.
    pub window_inactive: bool,
    /// Над чем ждём подсказку и когда показать.
    tip_wait: Option<(NodeId, f64)>,
    pub tooltip: Option<NodeId>,
    pub clipboard: Clipboard,
    pub theme_changed: bool,
    pub modifiers: Modifiers,
    /// Подсвеченный пункт меню.
    pub menu_item: Option<NodeId>,
    /// Какое подменю раскроется само и когда.
    pub menu_wait: Option<(NodeId, f64)>,
    /// Где открыто меню правой кнопки.
    pub menu_at: Point,
    /// Столбец таблицы, край которого тянут.
    pub resize: Option<crate::grid::Resize>,
    /// Граница `Grid`, которую тянут.
    pub split: Option<crate::composite::Split>,
    /// Таблица, столбец, который переставляют, и перед каким он встанет.
    pub reorder: Option<(NodeId, usize, usize)>,
    /// Диалог открыт, но фокус в него ещё не перешёл.
    pub dialog_opened: Option<NodeId>,
    /// Только что открытое поле правки ячейки и текст, который в него уже набрали.
    pub fresh_editor: Option<(NodeId, Option<String>)>,
}

impl InputState {
    /// Где мышь нажали в последний раз.
    pub fn last_press(&self) -> Option<Point> {
        self.last_click.map(|c| c.1)
    }

    pub fn forget(&mut self, id: NodeId) {
        self.hover.retain(|n| *n != id);
        let clear = |slot: &mut Option<NodeId>| {
            if *slot == Some(id) {
                *slot = None;
            }
        };
        clear(&mut self.pressed);
        clear(&mut self.pressed_at);
        clear(&mut self.focus);
        clear(&mut self.tooltip);
        clear(&mut self.menu_item);
    }
}

/// Ближайший контрол, который сам отвечает на нажатия.
fn is_active(ty: T) -> bool {
    [T::ButtonBase, T::ToggleSwitch, T::Slider, T::TextBox, T::PasswordBox, T::RichTextBox, T::Hyperlink, T::ComboBox, T::ListBoxItem, T::MenuItem, T::TreeViewItem, T::GridSplitter, T::ColorSpectrum, T::DatePicker, T::TimePicker]
        .iter()
        .any(|&t| ty.is(t))
}

impl Tree {
    /// Самый верхний элемент в точке окна.
    pub fn hit(&self, at: Point) -> Option<NodeId> {
        for &popup in self.popups.iter().rev() {
            if let Some(&child) = self.node(popup).and_then(|n| n.children.first())
                && let Some(found) = self.hit_in(child, at)
            {
                return Some(found);
            }
        }
        self.hit_in(self.root?, at)
    }

    /// `at` — в координатах внешнего элемента.
    fn hit_in(&self, id: NodeId, at: Point) -> Option<NodeId> {
        let node = self.node(id)?;
        if self.option(id, p::Visibility) != 0 || !self.flag(id, p::IsHitTestVisible) {
            return None;
        }
        let rect = node.rect;
        let mut local = Point::new(at.x - rect.x, at.y - rect.y);
        let origin = match self.get(id, p::RenderTransformOrigin) {
            Value::Point(v) => v,
            _ => [0.5, 0.5],
        };
        if let Some(t) = self.get(id, p::RenderTransform).transform(origin, (rect.width, rect.height)) {
            local = t.invert()?.apply(local);
        }
        let inside = Rect::new(0.0, 0.0, rect.width, rect.height).contains(local);
        let clips = node.ty == T::ScrollViewer || self.flag(id, p::ClipToBounds);
        if clips && !inside {
            return None;
        }
        if node.ty == T::Popup {
            return None;
        }
        if node.ty == T::ScrollViewer && self.bar_at(id, local).is_some() {
            return Some(id);
        }
        if inside && node.ty == T::TextBlock && let Some(link) = self.link_at(id, local) {
            return Some(link);
        }
        if node.ty == T::Viewbox {
            let (k, at) = self.viewbox(id);
            local = Point::new((local.x - at.0) / k.0.max(1e-4), (local.y - at.1) / k.1.max(1e-4));
        }
        // Под закреплёнными столбцами прокрученных как бы нет.
        let frozen = self.frozen_edge(id).filter(|f| local.x < f.1).map_or(usize::MAX, |f| f.0);
        let mut children = self.painted_children(id);
        children.truncate(frozen);
        for child in children.into_iter().rev() {
            if let Some(found) = self.hit_in(child, local) {
                return Some(found);
            }
        }
        // Прозрачная панель мышь не задерживает, контрол — всегда.
        let solid = match node.ty {
            T::TextBlock | T::Image | T::Path | T::Rectangle | T::Ellipse | T::Chart | T::TextPresenter | T::ColorSpectrum => true,
            T::ScrollViewer | T::ItemsPresenter => true,
            T::ContentDialog => false, // виден только в Popup
            ty if ty.is(T::Control) => true,
            _ => !self.get(id, p::Background).is_null(),
        };
        (inside && solid).then_some(id)
    }

    /// Полоса прокрутки в точке: вертикальная ли она.
    fn bar_at(&self, id: NodeId, at: Point) -> Option<bool> {
        let s = self.scroll(id)?;
        let rect = self[id].rect;
        if s.bars.1 && at.x >= rect.width - BAR_WIDE && at.x < rect.width {
            return Some(true);
        }
        (s.bars.0 && at.y >= rect.height - BAR_WIDE && at.y < rect.height).then_some(false)
    }

    fn details(&self) -> Details {
        Details { position: self.input.mouse, modifiers: self.input.modifiers, ..Details::default() }
    }

    /// Активный контрол, внутри которого находится элемент.
    fn active(&self, id: NodeId) -> Option<NodeId> {
        // Меню и список поверх окна не нажимают того, у кого они открыты.
        self.ancestors(id).take_while(|&n| self[n].ty != T::Popup).find(|&n| is_active(self[n].ty))
    }

    pub fn mouse_move(&mut self, at: Point) {
        self.input.mouse = at;
        let found = self.hit(at);
        self.hover_changed(found);
        if let Some(pressed) = self.input.pressed {
            self.drag(pressed, at);
        }
        if let Some(source) = self.input.pressed.or(found) {
            self.emit(Event::PointerMoved, source, self.details());
        }
    }

    pub fn mouse_leave(&mut self) {
        self.hover_changed(None);
    }

    fn hover_changed(&mut self, found: Option<NodeId>) {
        let now: Vec<NodeId> = found
            .map(|id| {
                // Под меню правой кнопки элемент не считается наведённым.
                let mut own = self.ancestors(id).collect::<Vec<_>>();
                if let Some(end) = own.iter().position(|&n| self.is_menu_edge(n)) {
                    own.truncate(end + 1);
                }
                own
            })
            .unwrap_or_default();
        let before = std::mem::replace(&mut self.input.hover, now.clone());
        // Полоса прокрутки становится шире под мышью.
        for &id in &now {
            if self.scroll(id).is_some() {
                let rect = self.window_rect(id);
                let local = Point::new(self.input.mouse.x - rect.x, self.input.mouse.y - rect.y);
                let on = self.bar_at(id, local).is_some();
                self.bar_active(id, on);
            }
        }
        if before == now {
            return;
        }
        for &id in before.iter().filter(|id| !now.contains(id)) {
            if self.exists(id) {
                self.bar_active(id, false);
                self.set_state(id, p::IsPointerOver, false);
                self.emit(Event::PointerExited, id, self.details());
            }
        }
        for &id in now.iter().filter(|id| !before.contains(id)) {
            self.set_state(id, p::IsPointerOver, true);
            self.emit(Event::PointerEntered, id, self.details());
        }
        let item = now.iter().copied().find(|&n| self[n].ty == T::MenuItem);
        self.menu_hover(item);
        let tip = now.iter().copied().find(|&n| !self.get(n, p::ToolTip).is_null());
        if self.input.tip_wait.map(|t| t.0) != tip {
            self.hide_tooltip();
            self.input.tip_wait = tip.map(|id| (id, self.time + TOOLTIP_DELAY));
        }
    }

    fn bar_active(&mut self, id: NodeId, on: bool) {
        if let Some(s) = self.scroll_mut(id)
            && s.active != on
            && s.drag.is_none()
        {
            s.active = on;
            self.paint_dirty = true;
        }
    }

    /// Состояние для триггеров, а не выбор программы.
    fn set_state(&mut self, id: NodeId, prop: u16, on: bool) {
        if self.exists(id) && self.flag(id, prop) != on {
            self.put(id, prop, Level::Local, Value::Bool(on), None);
        }
    }

    /// Первая половина нажатия: только событие `Preview…`.
    pub fn mouse_preview(&mut self) {
        if let Some(id) = self.hit(self.input.mouse) {
            self.emit(Event::PreviewPointerPressed, id, self.details());
        }
    }

    pub fn mouse_down(&mut self) {
        self.hide_tooltip();
        self.input.tip_wait = None;
        let at = self.input.mouse;
        let clicks = match self.input.last_click {
            Some((time, p, n))
                if self.time - time < DOUBLE_CLICK && (p.x - at.x).abs() < 4.0 && (p.y - at.y).abs() < 4.0 =>
            {
                n % 3 + 1
            }
            _ => 1,
        };
        self.input.last_click = Some((self.time, at, clicks));
        let found = self.hit(at);
        if self.dismiss_popups(found) {
            return;
        }
        let Some(id) = found else { return };
        self.input.pressed_at = Some(id);

        if self.scroll(id).is_some() {
            let rect = self.window_rect(id);
            let local = Point::new(at.x - rect.x, at.y - rect.y);
            if let Some(vertical) = self.bar_at(id, local) {
                self.press_bar(id, vertical, local);
                self.input.pressed = Some(id);
                return;
            }
        }
        // Открытая правка заменила содержимое ячейки, и нажатого элемента больше нет.
        if self.part_press(id) {
            return;
        }
        if self.grid_press(id, clicks) || !self.exists(id) {
            return;
        }
        match self.active(id) {
            Some(control) if self.is_enabled(control) => {
                self.input.pressed = Some(control);
                self.set_state(control, p::IsPressed, true);
                let ty = self[control].ty;
                if ty == T::TreeViewItem {
                    if let Some(view) = self.tree_of(control) {
                        self.focus(view, false);
                    }
                } else if !ty.is(T::ListBoxItem) {
                    self.focus(control, false);
                } else if let Some((owner, _)) = self.row_of(control)
                    && !self.drops_down(owner)
                {
                    self.focus(owner, false);
                }
                match ty {
                    T::Slider => self.slide(control, at),
                    T::ColorSpectrum => self.pick_color(control, at),
                    T::GridSplitter => self.split_press(control),
                    T::TextBox | T::PasswordBox | T::RichTextBox => {
                        self.edit_press(control, at, self.input.modifiers.shift, clicks);
                    }
                    T::RepeatButton => {
                        self.click(control);
                        self.input.repeat_at = Some(self.time + REPEAT_DELAY);
                    }
                    T::MenuItem => {
                        self.highlight(Some(control));
                        self.open_submenu(control);
                    }
                    T::TreeViewItem if clicks == 2 && !self.on_expander(control, id) => {
                        self.toggle_branch(control);
                    }
                    _ => {}
                }
            }
            Some(_) => {}
            None if self.ancestors(id).any(|n| self[n].ty == T::Popup) => {}
            None => {
                // Щелчок по пустому месту снимает фокус, а по списку — отдаёт ему.
                let list = self.ancestors(id).find(|&n| {
                    matches!(self[n].ty, T::ListBox | T::DataGrid | T::TreeView) && self.is_enabled(n)
                });
                match list {
                    Some(list) => self.focus(list, false),
                    None => self.clear_focus(),
                }
            }
        }
        self.emit(Event::PointerPressed, id, self.details());
        if clicks == 2 {
            self.emit(Event::DoubleTapped, id, self.details());
        }
    }

    pub fn mouse_up(&mut self) {
        self.input.repeat_at = None;
        let found = self.hit(self.input.mouse);
        let pressed = self.input.pressed.take();
        if self.input.resize.take().is_some() {
            return;
        }
        self.input.split = None;
        if let Some((grid, from, to)) = self.input.reorder.take() {
            if let Some(header) = pressed {
                self.set_state(header, p::IsPressed, false);
            }
            self.paint_dirty = true;
            if self.exists(grid) {
                self.move_column(grid, from, to);
            }
            return;
        }
        if let Some(control) = pressed {
            if let Some(s) = self.scroll_mut(control)
                && s.drag.take().is_some()
            {
                self.input.pressed_at = None;
                self.paint_dirty = true;
                return;
            }
            self.set_state(control, p::IsPressed, false);
            let over = found.is_some_and(|f| self.is_inside(f, control));
            if over && self.exists(control) && self.is_enabled(control) {
                self.release(control);
            }
        }
        if let Some(id) = found.or(pressed)
            && self.exists(id)
        {
            self.emit(Event::PointerReleased, id, self.details());
            if self.input.pressed_at.take() == Some(id) {
                self.emit(Event::Tapped, id, self.details());
            }
        }
    }

    /// Стрелка, которая раскрывает ветку дерева.
    fn on_expander(&self, item: NodeId, at: NodeId) -> bool {
        self.flag(item, p::HasItems) && self.part(item, "Expander").is_some_and(|e| self.is_inside(at, e))
    }

    /// Мышь отпущена над тем же контролом.
    fn release(&mut self, id: NodeId) {
        match self[id].ty {
            T::RepeatButton => {}
            T::Hyperlink => self.click(id),
            T::MenuItem => {
                if !self.flag(id, p::HasItems) {
                    self.click(id);
                }
            }
            T::TreeViewItem => {
                if self.input.pressed_at.is_some_and(|at| self.exists(at) && self.on_expander(id, at)) {
                    self.toggle_branch(id);
                } else {
                    self.set(id, p::IsSelected, true);
                }
            }
            ty if ty.is(T::ButtonBase) || ty == T::ToggleSwitch => self.click(id),
            T::ComboBox | T::DatePicker | T::TimePicker => {
                let open = self.flag(id, p::IsDropDownOpen);
                self.open_combo(id, !open);
            }
            ty if ty.is(T::ListBoxItem) => {
                if let Some((owner, index)) = self.row_of(id)
                    && self[owner].ty.is(T::Selector)
                {
                    match self[owner].ty {
                        // Строка таблицы выбрана ещё при нажатии.
                        T::DataGrid => return,
                        T::AutoSuggestBox => return self.choose_suggestion(owner, index),
                        _ => self.select_click(owner, index),
                    }
                    if self[owner].ty == T::TabControl {
                        self.scroll_to_row(owner, index);
                    }
                    if self[owner].ty == T::ComboBox {
                        self.open_combo(owner, false);
                    }
                }
            }
            _ => {}
        }
    }

    /// Нажатие кнопки мышью, клавишей или из кода.
    pub fn click(&mut self, id: NodeId) {
        if self.part_click(id) {
            return;
        }
        match self[id].ty {
            T::CheckBox | T::ToggleButton => {
                let on = !self.flag(id, p::IsChecked);
                self.set(id, p::IsChecked, on);
            }
            T::RadioButton => self.set(id, p::IsChecked, true),
            T::DataGridColumnHeader => return self.sort_by_header(id),
            T::MenuItem => {
                self.close_menus();
                if self.flag(id, p::IsCheckable) {
                    let on = !self.flag(id, p::IsChecked);
                    self.set(id, p::IsChecked, on);
                }
            }
            T::ToggleSwitch => {
                let on = !self.flag(id, p::IsOn);
                self.set(id, p::IsOn, on);
                return;
            }
            T::HyperlinkButton | T::Hyperlink => {
                let uri = self.text(id, p::NavigateUri);
                if !uri.is_empty() {
                    self.queue.push_back(Action::OpenUri(uri.to_string()));
                }
            }
            _ => {}
        }
        self.emit(Event::Click, id, self.details());
        if let Some(place) = self.command(id) {
            self.queue.push_back(Action::Command { node: id, place });
        }
    }

    fn drag(&mut self, id: NodeId, at: Point) {
        if let Some(resize) = self.input.resize {
            return self.resize_drag(resize);
        }
        if let Some(split) = self.input.split.clone() {
            return self.split_drag(&split, at);
        }
        if let Some((vertical, from, start)) = self.scroll(id).and_then(|s| s.drag) {
            let s = self.scroll(id).expect("проверено выше");
            let (all, view, now, mouse) = if vertical {
                (s.extent.1, s.viewport.1, s.y, at.y)
            } else {
                (s.extent.0, s.viewport.0, s.x, at.x)
            };
            let (length, _) = thumb(all, view, 0.0);
            let k = (all - view) / (view - length).max(1.0);
            let to = start + (mouse - from) * k;
            if vertical {
                self.scroll_by(id, 0.0, to - now);
            } else {
                self.scroll_by(id, to - now, 0.0);
            }
            return;
        }
        match self[id].ty {
            T::Slider => self.slide(id, at),
            T::ColorSpectrum => self.pick_color(id, at),
            T::DataGridColumnHeader => self.reorder_drag(id, at),
            T::TextBox | T::PasswordBox | T::RichTextBox => self.edit_drag(id, at),
            ty if ty.is(T::ButtonBase) || ty == T::ToggleSwitch => {
                // Увели мышь с кнопки — она выглядит отпущенной.
                let over = self.hit(at).is_some_and(|f| self.is_inside(f, id));
                self.set_state(id, p::IsPressed, over);
            }
            _ => {}
        }
    }

    fn press_bar(&mut self, id: NodeId, vertical: bool, at: Point) {
        let mouse = self.input.mouse;
        let Some(s) = self.scroll_mut(id) else { return };
        let (all, view, now, point, start) = if vertical {
            (s.extent.1, s.viewport.1, s.y, at.y, mouse.y)
        } else {
            (s.extent.0, s.viewport.0, s.x, at.x, mouse.x)
        };
        let (length, top) = thumb(all, view, now);
        if (top..top + length).contains(&point) {
            s.drag = Some((vertical, start, now));
            s.active = true;
            return;
        }
        // Щелчок мимо бегунка листает на страницу.
        let page = if point < top { -view } else { view };
        s.drag = Some((vertical, start, now));
        if vertical { self.scroll_by(id, 0.0, page) } else { self.scroll_by(id, page, 0.0) };
        if let Some(s) = self.scroll_mut(id) {
            s.drag = Some((vertical, start, if vertical { s.y } else { s.x }));
        }
    }

    fn slide(&mut self, id: NodeId, at: Point) {
        let track = self.subtree(id).into_iter().find(|&n| self[n].ty == T::Track);
        let Some(track) = track else { return };
        let rect = self.window_rect(track);
        let thumb = self[track].children.get(1).map_or(0.0, |&t| self[t].desired.0.min(self[t].desired.1));
        let vertical = self.option(id, p::Orientation) == 0 && self.is_set(id, p::Orientation);
        let part = if vertical {
            1.0 - (at.y - rect.y - thumb / 2.0) / (rect.height - thumb).max(1.0)
        } else {
            (at.x - rect.x - thumb / 2.0) / (rect.width - thumb).max(1.0)
        };
        let (min, max) = (self.number(id, p::Minimum), self.number(id, p::Maximum));
        self.slide_to(id, min + part.clamp(0.0, 1.0) * (max - min));
    }

    fn slide_to(&mut self, id: NodeId, value: f32) {
        let (min, max) = (self.number(id, p::Minimum), self.number(id, p::Maximum));
        let step = self.number(id, p::StepFrequency);
        let mut value = value.clamp(min.min(max), max);
        if step > 0.0 {
            // Через f64: иначе шаг 0.1 даёт 0.70000005.
            let n = ((value - min) / step).round();
            value = (f64::from(min) + f64::from(n) * step.to_string().parse::<f64>().unwrap_or(1.0)) as f32;
            value = value.min(max);
        }
        self.set(id, p::Value, value);
    }

    pub fn wheel(&mut self, lines: f32) {
        let Some(id) = self.hit(self.input.mouse) else { return };
        let details = Details { wheel: lines, ..self.details() };
        self.emit(Event::PointerWheelChanged, id, details);
        let distance = -lines * 16.0;
        let sideways = self.input.modifiers.shift;
        // Открытый ComboBox листается сам, страница под ним стоит.
        let areas: Vec<NodeId> = self.ancestors(id).filter(|&n| self.scroll(n).is_some()).collect();
        for area in areas {
            // Лента вкладок прокручивается вбок и без полосы.
            let only_x = self
                .scroll(area)
                .is_some_and(|s| s.extent.1 <= s.viewport.1 + 0.5 && s.extent.0 > s.viewport.0 + 0.5);
            let moved = if sideways || only_x {
                self.scroll_by(area, distance, 0.0)
            } else {
                self.scroll_by(area, 0.0, distance)
            };
            if moved {
                break;
            }
        }
        self.hide_tooltip();
    }

    // ---- всплывающее ----

    /// Нажатие мимо открытого списка закрывает его и больше ничего не делает.
    fn dismiss_popups(&mut self, found: Option<NodeId>) -> bool {
        let mut closed = false;
        let mut inside = false;
        for popup in self.popups.clone().into_iter().rev() {
            if Some(popup) == self.input.tooltip || !self.exists(popup) {
                continue;
            }
            let owner = self[popup].scope.templated.filter(|&o| self.exists(o));
            if owner.is_some_and(|o| self[o].ty == T::ContentDialog) {
                inside = true; // диалог закрывают его кнопки
                break;
            }
            if found.is_some_and(|f| self.is_inside(f, popup)) {
                inside = true;
                break;
            }
            self.close_popup(popup);
            closed = true;
        }
        // Нажатие в самом меню закрывает лишние подменю, но остаётся нажатием.
        closed && !inside
    }

    pub(crate) fn open_combo(&mut self, id: NodeId, open: bool) {
        self.set(id, p::IsDropDownOpen, open);
        if open {
            let index = self.number(id, p::SelectedIndex);
            self.layout();
            if index >= 0.0 {
                self.scroll_to_row(id, index as usize);
            }
            self.dropped(id);
        }
    }

    pub(crate) fn hide_tooltip(&mut self) {
        if let Some(tip) = self.input.tooltip.take() {
            self.popups.retain(|n| *n != tip);
            self.destroy(tip);
            self.paint_dirty = true;
        }
    }

    fn show_tooltip(&mut self, id: NodeId) {
        let content = self.get(id, p::ToolTip);
        let scope = Scope { component: self[id].scope.component, templated: None, level: Level::Local };
        self.loading += 1;
        let popup = self.create(T::Popup, Some(id), scope);
        self.put(popup, p::Placement, Level::Local, Value::Enum(4), None);
        self.put(popup, p::IsHitTestVisible, Level::Local, Value::Bool(false), None);
        let tip = match content {
            Value::Node(node) if self.exists(node) && self[node].ty == T::ToolTip => node,
            content => {
                let tip = self.create(T::ToolTip, Some(popup), scope);
                self.put(tip, p::Content, Level::Local, content, None);
                self.finish(tip);
                tip
            }
        };
        self[popup].children.push(tip);
        self.finish(popup);
        self.loading -= 1;
        self.popups.push(popup);
        self.input.tooltip = Some(popup);
        self.layout_dirty = true;
    }

    // ---- фокус ----

    fn can_focus(&self, id: NodeId) -> bool {
        let ty = self[id].ty;
        let focusable = [
            T::ButtonBase,
            T::ToggleSwitch,
            T::Slider,
            T::TextBox,
            T::PasswordBox,
            T::RichTextBox,
            T::ComboBox,
            T::ListBox,
            T::TabControl,
            T::NavigationView,
            T::Calendar,
            T::DatePicker,
            T::TimePicker,
            T::GridSplitter,
            T::TreeView,
            T::DataGrid,
        ]
        .iter()
        .any(|&t| ty.is(t));
        focusable
            && !(ty == T::ComboBox && self.flag(id, p::IsEditable))
            && self.flag(id, p::IsTabStop)
            && self.is_enabled(id)
            && self.ancestors(id).all(|n| self.option(n, p::Visibility) == 0)
    }

    pub fn focus(&mut self, id: NodeId, keyboard: bool) {
        let old = self.input.focus;
        if old == Some(id) {
            self.set_state(id, p::IsKeyboardFocused, keyboard);
            return;
        }
        if !self.can_focus(id) {
            // У поля с кнопками фокус живёт внутри.
            if let Some(input) = self.part(id, "Input").filter(|&n| n != id) {
                self.focus(input, keyboard);
            }
            return;
        }
        self.input.focus = Some(id);
        if let Some(old) = old {
            self.lost(old);
        }
        self.set_state(id, p::IsFocused, true);
        self.set_state(id, p::IsKeyboardFocused, keyboard);
        let time = self.time;
        if let Some(edit) = self.edit_mut(id) {
            edit.active_at = time;
        }
        if keyboard && self.edit(id).is_some() {
            self.select_all(id);
        }
        self.emit(Event::GotFocus, id, Details::default());
        self.layout_dirty = true;
    }

    fn lost(&mut self, id: NodeId) {
        if !self.exists(id) {
            return;
        }
        self.set_state(id, p::IsFocused, false);
        self.set_state(id, p::IsKeyboardFocused, false);
        self.flush_on_lost_focus(id);
        if self.drops_down(id) && self.flag(id, p::IsDropDownOpen) {
            self.open_combo(id, false);
        }
        self.part_lost(id);
        self.emit(Event::LostFocus, id, Details::default());
    }

    pub fn clear_focus(&mut self) {
        if let Some(old) = self.input.focus.take() {
            self.lost(old);
        }
    }

    pub(crate) fn move_focus(&mut self, back: bool) {
        // Из открытого диалога Tab не выходит.
        let dialog = self.dialog().and_then(|d| {
            let popup = self.popups.iter().rev().find(|&&q| self[q].scope.templated == Some(d))?;
            self[*popup].children.first().copied()
        });
        let Some(root) = dialog.or(self.root) else { return };
        // Порядок — как в разметке: сначала элемент, затем вложенные в него.
        let mut order = Vec::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if self.can_focus(id) {
                order.push(id);
            }
            stack.extend(self[id].children.iter().rev().filter(|&&c| self[c].ty != T::Popup));
        }
        order.sort_by(|&a, &b| self.number(a, p::TabIndex).total_cmp(&self.number(b, p::TabIndex)));
        if order.is_empty() {
            return;
        }
        let at = self.input.focus.and_then(|f| order.iter().position(|&n| n == f));
        let next = match (at, back) {
            (None, false) => 0,
            (None, true) => order.len() - 1,
            (Some(i), false) => (i + 1) % order.len(),
            (Some(i), true) => (i + order.len() - 1) % order.len(),
        };
        self.focus(order[next], true);
        self.reveal(order[next]);
    }

    /// Прокручивает внешние области, чтобы элемент было видно.
    pub fn reveal(&mut self, id: NodeId) {
        let areas: Vec<NodeId> = self.ancestors(id).skip(1).filter(|&n| self.scroll(n).is_some()).collect();
        for area in areas {
            let (inner, outer) = (self.window_rect(id), self.window_rect(area));
            let shift = |a: f32, size: f32, b: f32, all: f32| {
                if a < b {
                    a - b
                } else if a + size > b + all {
                    (a + size - b - all).min(a - b)
                } else {
                    0.0
                }
            };
            let x = shift(inner.x, inner.width, outer.x, outer.width);
            let y = shift(inner.y, inner.height, outer.y, outer.height);
            if self.scroll_by(area, x, y) {
                self.layout();
            }
        }
    }

    // ---- клавиатура ----

    /// Куда приходит клавиша.
    pub fn key_target(&self) -> Option<NodeId> {
        self.input.focus.or(self.root)
    }

    pub fn key_event(&mut self, event: Event, key: Option<Key>, name: &str) {
        if let Some(target) = self.key_target() {
            let details = Details { key, key_name: name.to_owned(), ..self.details() };
            self.emit(event, target, details);
        }
    }

    /// Действие клавиши в самом контроле.
    pub fn key_action(&mut self, key: Option<Key>, name: &str) {
        let mods = self.input.modifiers;
        let focus = self.input.focus;
        let modal = self.dialog().is_some();
        if (!modal || self.has_menu()) && self.menu_key(key, name) || !modal && self.hotkey(key, name) {
            return;
        }
        if focus.is_some_and(|f| self.exists(f) && self.part_key(f, key, name)) || self.dialog_key(key) {
            return;
        }
        if focus.is_some_and(|f| self.exists(f) && self.edit_cell_key(f, key)) {
            return;
        }
        if key == Some(Key::Tab) {
            let inside = focus
                .is_some_and(|f| self.edit(f).is_some() && (self[f].ty == T::RichTextBox || self.flag(f, p::AcceptsReturn)));
            if !inside || mods.command {
                self.move_focus(mods.shift);
            } else if let Some(id) = focus {
                self.edit_input(id, "\t");
            }
            return;
        }
        let Some(id) = focus.filter(|&f| self.exists(f)) else { return };
        if self.edit(id).is_some() {
            match key {
                Some(key) => self.edit_key(id, key, name, mods),
                None => self.edit_shortcut(id, name, mods),
            };
            return;
        }
        match self[id].ty {
            ty if ty.is(T::ButtonBase) || ty == T::ToggleSwitch => {
                if matches!(key, Some(Key::Space | Key::Enter)) {
                    self.click(id);
                } else if ty == T::RadioButton && matches!(key, Some(Key::Up | Key::Down | Key::Left | Key::Right)) {
                    self.next_radio(id, matches!(key, Some(Key::Down | Key::Right)));
                }
            }
            T::Slider => {
                let value = self.number(id, p::Value);
                let small = self.number(id, p::SmallChange).max(self.number(id, p::StepFrequency));
                let large = self.number(id, p::LargeChange);
                let to = match (key, name) {
                    (Some(Key::Left | Key::Down), _) => value - small,
                    (Some(Key::Right | Key::Up), _) => value + small,
                    (Some(Key::Home), _) => self.number(id, p::Minimum),
                    (Some(Key::End), _) => self.number(id, p::Maximum),
                    (_, "PageUp") => value + large,
                    (_, "PageDown") => value - large,
                    _ => return,
                };
                self.slide_to(id, to);
            }
            T::Calendar => self.calendar_key(id, key, name),
            T::DatePicker | T::TimePicker => self.picker_key(id, key, name),
            T::GridSplitter => self.split_key(id, key),
            T::DataGrid => self.grid_key(id, key, name),
            T::TreeView => self.tree_key(id, key, name),
            T::TabControl => self.tab_key(id, key),
            ty if ty.is(T::Selector) => self.list_key(id, key, name),
            _ => {}
        }
    }

    fn next_radio(&mut self, id: NodeId, forward: bool) {
        let Some(parent) = self[id].parent else { return };
        let group: Vec<NodeId> = self[parent]
            .children
            .iter()
            .copied()
            .filter(|&n| self[n].ty == T::RadioButton && self.can_focus(n))
            .collect();
        let Some(at) = group.iter().position(|&n| n == id) else { return };
        let next = if forward { (at + 1) % group.len() } else { (at + group.len() - 1) % group.len() };
        self.focus(group[next], true);
        self.click(group[next]);
    }

    /// Соседняя доступная вкладка.
    fn tab_key(&mut self, id: NodeId, key: Option<Key>) {
        let count = self.item_count(id) as i64;
        let now = self.number(id, p::SelectedIndex) as i64;
        let (mut at, step) = match key {
            Some(Key::Left | Key::Up) => (now - 1, -1),
            Some(Key::Right | Key::Down) => (now + 1, 1),
            Some(Key::Home) => (0, 1),
            Some(Key::End) => (count - 1, -1),
            _ => return,
        };
        let made = self.presenter_of(id).and_then(|q| self.rows(q)).map(|r| r.made.clone()).unwrap_or_default();
        while (0..count).contains(&at) {
            let row = made.iter().find(|r| r.0 as i64 == at).map(|r| r.1);
            if row.is_none_or(|r| self.is_enabled(r) && self.option(r, p::Visibility) == 0) {
                self.set(id, p::SelectedIndex, at as f32);
                self.scroll_to_row(id, at as usize);
                return;
            }
            at += step;
        }
    }

    pub(crate) fn list_key(&mut self, id: NodeId, key: Option<Key>, name: &str) {
        let combo = self[id].ty == T::ComboBox;
        let open = combo && self.flag(id, p::IsDropDownOpen);
        if combo {
            match key {
                Some(Key::Escape) if open => return self.open_combo(id, false),
                Some(Key::Enter | Key::Space) => return self.open_combo(id, !open),
                _ => {}
            }
        }
        let count = self.item_count(id);
        if count == 0 {
            return;
        }
        match key {
            Some(Key::SelectAll) => return self.select_everything(id),
            Some(Key::Space) if self.option(id, p::SelectionMode) == 1 => {
                let row = self[id].anchor;
                return self.select_click(id, row);
            }
            _ => {}
        }
        // Когда строк выбрано несколько, стрелки идут от последней пройденной.
        let now = if self.option(id, p::SelectionMode) == 1 && self.selects_many(id) {
            self[id].anchor as f32
        } else {
            self.number(id, p::SelectedIndex)
        };
        let page = 8.0;
        let to = match (key, name) {
            (Some(Key::Up), _) => now - 1.0,
            (Some(Key::Down), _) => now + 1.0,
            (Some(Key::Home), _) => 0.0,
            (Some(Key::End), _) => count as f32 - 1.0,
            (_, "PageUp") => now - page,
            (_, "PageDown") => now + page,
            _ => return,
        };
        let to = to.clamp(0.0, count as f32 - 1.0);
        self.step_select(id, to as usize);
        self.scroll_to_row(id, to as usize);
    }

    pub fn text_input(&mut self, text: &str) {
        if let Some(id) = self.input.focus
            && self.edit(id).is_some()
        {
            if let Some(edit) = self.edit_mut(id) {
                edit.preedit.clear();
            }
            self.edit_input(id, text);
        } else if let Some(id) = self.input.focus
            && self.exists(id)
            && self[id].ty == T::DataGrid
            && !text.trim().is_empty()
        {
            // Печать в таблице сразу открывает правку ячейки.
            self.begin_edit(id, Some(text.to_owned()));
        }
    }

    pub fn preedit(&mut self, text: &str) {
        if let Some(id) = self.input.focus
            && self.edit(id).is_some()
        {
            self.edit_preedit(id, text);
        }
    }

    // ---- время ----

    /// Двигает всё, что зависит от времени. `true` — нужен следующий кадр сразу.
    pub fn tick(&mut self, time: f64) -> bool {
        self.time = time;
        let mut running = self.animate();
        self.menu_tick(time);
        if let Some((id, at)) = self.input.tip_wait
            && time >= at
            && self.input.tooltip.is_none()
        {
            self.input.tip_wait = Some((id, f64::INFINITY));
            if self.exists(id) {
                self.show_tooltip(id);
            }
        }
        if let Some(at) = self.input.repeat_at
            && time >= at
            && let Some(id) = self.input.pressed
        {
            self.input.repeat_at = Some(time + REPEAT_EVERY);
            if self.flag(id, p::IsPressed) {
                self.click(id);
            }
        }
        if self.has_endless_animation() {
            self.paint_dirty = true;
            running = true;
        }
        // С тем, что нарисовано, а не с «20 мс назад»: цикл окна просыпается позже срока
        // (FossAi — до 30 мс), и пропущенная смена оставляла каретку погашенной.
        if self.caret_shown() != self.input.caret_painted {
            self.paint_dirty = true;
        }
        running
    }

    /// Кольцо и полоса ожидания крутятся, пока видны.
    fn has_endless_animation(&self) -> bool {
        let Some(root) = self.root else { return false };
        self.subtree(root).into_iter().any(|id| {
            let ty = self[id].ty;
            (ty == T::ProgressBar && self.flag(id, p::IsIndeterminate)
                || ty == T::ProgressRing && self.flag(id, p::IsIndeterminate) && self.flag(id, p::IsActive))
                && self.ancestors(id).all(|n| self.option(n, p::Visibility) == 0)
        })
    }

    fn caret_shown_at(&self, time: f64) -> bool {
        self.input
            .focus
            .and_then(|f| self.edit(f))
            .is_some_and(|e| {
                let passed = (time - e.active_at).max(0.0);
                passed >= CARET_REST || ((passed / 0.53) as u64).is_multiple_of(2)
            })
    }

    pub fn caret_shown(&self) -> bool {
        !self.input.window_inactive && self.caret_shown_at(self.time)
    }

    /// Окно стало активным или перестало: каретка мигает только в активном, с начала фазы.
    pub fn set_window_active(&mut self, active: bool) {
        self.input.window_inactive = !active;
        let time = self.time;
        if active
            && let Some(id) = self.input.focus
            && let Some(edit) = self.edit_mut(id)
        {
            edit.active_at = time;
        }
        if self.input.focus.is_some_and(|f| self.edit(f).is_some()) {
            self.paint_dirty = true;
        }
    }

    /// Когда проснуться, если ничего не происходит.
    pub fn next_wakeup(&self) -> Option<f64> {
        let caret = self.input.focus.filter(|_| !self.input.window_inactive).and_then(|f| self.edit(f)).and_then(|e| {
            let passed = (self.time - e.active_at).max(0.0);
            (passed < CARET_REST).then(|| e.active_at + ((passed / 0.53).floor() + 1.0) * 0.53)
        });
        let tip = self.input.tip_wait.map(|t| t.1).filter(|t| t.is_finite());
        let menu = self.input.menu_wait.map(|w| w.1);
        [caret, tip, menu, self.input.repeat_at].into_iter().flatten().min_by(f64::total_cmp)
    }

    /// Дети в порядке рисования.
    pub(crate) fn painted_children(&self, id: NodeId) -> Vec<NodeId> {
        let mut children = self[id].children.clone();
        if children.iter().any(|&c| self.is_set(c, p::PanelZIndex)) {
            children.sort_by(|&a, &b| {
                self.number(a, p::PanelZIndex).total_cmp(&self.number(b, p::PanelZIndex))
            });
        }
        children
    }
}

/// Длина и место бегунка на полосе.
pub(crate) fn thumb(all: f32, view: f32, at: f32) -> (f32, f32) {
    if all <= view {
        return (view, 0.0);
    }
    let length = (view * view / all).max(24.0).min(view);
    (length, (view - length) * at / (all - view))
}
