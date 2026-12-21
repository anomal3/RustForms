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
    /// Над чем ждём подсказку и когда показать.
    tip_wait: Option<(NodeId, f64)>,
    pub tooltip: Option<NodeId>,
    pub clipboard: Clipboard,
    pub theme_changed: bool,
    pub modifiers: Modifiers,
}

impl InputState {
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
    }
}

/// Ближайший контрол, который сам отвечает на нажатия.
fn is_active(ty: T) -> bool {
    [T::ButtonBase, T::ToggleSwitch, T::Slider, T::TextBox, T::PasswordBox, T::ComboBox, T::ListBoxItem]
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
        for child in self.painted_children(id).into_iter().rev() {
            if let Some(found) = self.hit_in(child, local) {
                return Some(found);
            }
        }
        // Прозрачная панель мышь не задерживает, контрол — всегда.
        let solid = match node.ty {
            T::TextBlock | T::Image | T::Path | T::Rectangle | T::Ellipse | T::TextPresenter => true,
            T::ScrollViewer | T::ItemsPresenter => true,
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
        self.ancestors(id).find(|&n| is_active(self[n].ty))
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
        let now: Vec<NodeId> = found.map(|id| self.ancestors(id).collect()).unwrap_or_default();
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
        match self.active(id) {
            Some(control) if self.is_enabled(control) => {
                self.input.pressed = Some(control);
                self.set_state(control, p::IsPressed, true);
                let ty = self[control].ty;
                if !ty.is(T::ListBoxItem) {
                    self.focus(control, false);
                } else if let Some((owner, _)) = self.row_of(control)
                    && self[owner].ty == T::ListBox
                {
                    self.focus(owner, false);
                }
                match ty {
                    T::Slider => self.slide(control, at),
                    T::TextBox | T::PasswordBox => {
                        self.edit_press(control, at, self.input.modifiers.shift, clicks);
                    }
                    T::RepeatButton => {
                        self.click(control);
                        self.input.repeat_at = Some(self.time + REPEAT_DELAY);
                    }
                    _ => {}
                }
            }
            Some(_) => {}
            None => {
                // Щелчок по пустому месту снимает фокус, а по списку — отдаёт ему.
                let list = self.ancestors(id).find(|&n| self[n].ty == T::ListBox && self.is_enabled(n));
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

    pub fn right_up(&mut self) {
        if let Some(id) = self.hit(self.input.mouse) {
            self.emit(Event::RightTapped, id, self.details());
        }
    }

    /// Мышь отпущена над тем же контролом.
    fn release(&mut self, id: NodeId) {
        match self[id].ty {
            T::RepeatButton => {}
            ty if ty.is(T::ButtonBase) || ty == T::ToggleSwitch => self.click(id),
            T::ComboBox => {
                let open = self.flag(id, p::IsDropDownOpen);
                self.open_combo(id, !open);
            }
            ty if ty.is(T::ListBoxItem) => {
                if let Some((owner, index)) = self.row_of(id)
                    && self[owner].ty.is(T::Selector)
                {
                    self.set(owner, p::SelectedIndex, index as f32);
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
        match self[id].ty {
            T::CheckBox | T::ToggleButton => {
                let on = !self.flag(id, p::IsChecked);
                self.set(id, p::IsChecked, on);
            }
            T::RadioButton => self.set(id, p::IsChecked, true),
            T::ToggleSwitch => {
                let on = !self.flag(id, p::IsOn);
                self.set(id, p::IsOn, on);
                return;
            }
            T::HyperlinkButton => {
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
            T::TextBox | T::PasswordBox => self.edit_drag(id, at),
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
            let only_x = self.scroll(area).is_some_and(|s| !s.bars.1 && s.bars.0);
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
        for popup in self.popups.clone().into_iter().rev() {
            if Some(popup) == self.input.tooltip || !self.exists(popup) {
                continue;
            }
            if found.is_some_and(|f| self.is_inside(f, popup)) {
                break;
            }
            let owner = self[popup].scope.templated.filter(|&o| self.exists(o));
            match owner {
                Some(combo) if self[combo].ty == T::ComboBox => self.open_combo(combo, false),
                _ => self.set(popup, p::IsOpen, false),
            }
            closed = true;
        }
        closed
    }

    pub(crate) fn open_combo(&mut self, id: NodeId, open: bool) {
        self.set(id, p::IsDropDownOpen, open);
        if open {
            let index = self.number(id, p::SelectedIndex);
            self.layout();
            if index >= 0.0 {
                self.scroll_to_row(id, index as usize);
            }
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
            T::ComboBox,
            T::ListBox,
        ]
        .iter()
        .any(|&t| ty.is(t));
        focusable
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
        if self[id].ty == T::ComboBox && self.flag(id, p::IsDropDownOpen) {
            self.open_combo(id, false);
        }
        self.emit(Event::LostFocus, id, Details::default());
    }

    pub fn clear_focus(&mut self) {
        if let Some(old) = self.input.focus.take() {
            self.lost(old);
        }
    }

    fn move_focus(&mut self, back: bool) {
        let Some(root) = self.root else { return };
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
        if key == Some(Key::Tab) {
            let inside = focus.is_some_and(|f| self.edit(f).is_some() && self.flag(f, p::AcceptsReturn));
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

    fn list_key(&mut self, id: NodeId, key: Option<Key>, name: &str) {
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
        let now = self.number(id, p::SelectedIndex);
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
        self.set(id, p::SelectedIndex, to);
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
        if self.caret_shown() != self.caret_shown_at(time - 0.02) {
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
            .is_some_and(|e| (((time - e.active_at).max(0.0) / 0.53) as u64).is_multiple_of(2))
    }

    pub fn caret_shown(&self) -> bool {
        self.caret_shown_at(self.time)
    }

    /// Когда проснуться, если ничего не происходит.
    pub fn next_wakeup(&self) -> Option<f64> {
        let caret = self.input.focus.and_then(|f| self.edit(f)).map(|e| {
            let passed = (self.time - e.active_at).max(0.0);
            e.active_at + ((passed / 0.53).floor() + 1.0) * 0.53
        });
        let tip = self.input.tip_wait.map(|t| t.1).filter(|t| t.is_finite());
        [caret, tip, self.input.repeat_at].into_iter().flatten().min_by(f64::total_cmp)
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
