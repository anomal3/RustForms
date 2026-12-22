//! Контролы, собранные шаблоном из других: поле с кнопками, календарь, диалог, боковое меню.
//!
//! Части находятся по `x:Name` в шаблоне, поэтому свой шаблон с теми же именами работает так же.

use std::rc::Rc;

use rustforms_platform::input::Key;
use rustxaml_markup::{
    schema::{Event, Prop, T, has_prop, p},
    value::{BrushLiteral, GridLength},
};
use rustxaml_render::{Color, Point, Rect};

use crate::{
    binding::Reader,
    controls::State,
    date::{Date, MONTHS},
    events::Details,
    tree::{Level, NodeId, Scope, Tree},
    value::{Value, argb},
};

/// Уже этой ширины боковое меню сворачивается само.
const NARROW: f32 = 640.0;

/// Граница `Grid`, которую тянут мышью.
#[derive(Clone, Debug)]
pub(crate) struct Split {
    grid: NodeId,
    columns: bool,
    /// Номера столбцов или строк по обе стороны.
    pair: (usize, usize),
    mouse: Point,
    sizes: Vec<f32>,
}

/// Оттенок, насыщенность, яркость и непрозрачность, от 0 до 1.
type Hsva = [f32; 4];

fn to_hsva(argb: u32) -> Hsva {
    let [a, r, g, b] = argb.to_be_bytes().map(|v| f32::from(v) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, if max == 0.0 { 0.0 } else { d / max }, max, a]
}

pub(crate) fn from_hsva([h, s, v, a]: Hsva) -> Color {
    let part = |n: f32| {
        let k = (n + h * 6.0).rem_euclid(6.0);
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    let byte = |v: f32| (v * 255.0).round() as u8;
    Color::rgba(byte(part(5.0)), byte(part(3.0)), byte(part(1.0)), byte(a))
}

/// `09:30`, `9:5`, `930`.
fn parse_time(text: &str) -> Option<(u8, u8)> {
    let text = text.trim();
    let (h, m) = match text.split_once([':', '.']) {
        Some((h, m)) => (h, m.split(':').next().unwrap_or("")),
        None if text.len() > 2 && text.is_ascii() => text.split_at(text.len() - 2),
        None => (text, "0"),
    };
    let (h, m) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

impl Tree {
    /// Чья это часть шаблона и как она называется.
    pub(crate) fn part_of(&self, id: NodeId) -> Option<(NodeId, Rc<str>)> {
        let owner = self.node(id)?.scope.templated.filter(|&o| self.exists(o))?;
        let name = self[owner].parts.iter().find(|q| q.1 == id)?.0.clone();
        Some((owner, name))
    }

    pub(crate) fn drops_down(&self, id: NodeId) -> bool {
        has_prop(self[id].ty, p::IsDropDownOpen)
    }

    fn set_part(&mut self, owner: NodeId, name: &str, prop: Prop, value: impl Into<Value>) {
        if let Some(part) = self.part(owner, name) {
            self.set(part, prop, value);
        }
    }

    // ---- построение и свойства ----

    /// Шаблон построен: части получают начальные значения.
    pub(crate) fn composite_built(&mut self, id: NodeId) {
        match self[id].ty {
            T::NumberBox => self.show_number(id),
            T::Calendar => {
                self.make_days(id);
                self.show_month(id);
            }
            T::DatePicker | T::TimePicker => {
                if self[id].ty == T::TimePicker {
                    self.make_times(id);
                }
                self.show_picked(id);
            }
            T::ColorPicker => self.show_color(id),
            T::ComboBox | T::AutoSuggestBox => self.show_typed(id),
            T::SplitView => {
                self.settle_home(id, p::Pane);
                self.show_pane(id);
            }
            T::NavigationView => self.settle_home(id, p::Content),
            _ => {}
        }
    }

    /// Свойство составного контрола изменилось.
    pub(crate) fn composite_changed(&mut self, id: NodeId, prop: Prop, new: &Value) {
        let ty = self[id].ty;
        match (ty, prop) {
            (T::NumberBox, p::Value | p::NumberMinimum | p::NumberMaximum | p::DecimalPlaces) => {
                if self.fix_number(id) {
                    return; // исправленное значение придёт сюда ещё раз
                }
                self.show_number(id);
                if prop == p::Value {
                    self.notify(Event::ValueChanged, id);
                }
            }
            (T::Calendar, p::SelectedDate) => {
                if let Some(date) = Date::parse(&new.text()) {
                    self.put(id, p::DisplayDate, Level::Local, date.to_string().into(), None);
                }
                self.show_month(id);
                self.notify(Event::DateChanged, id);
            }
            (T::Calendar, p::DisplayDate | p::MinDate | p::MaxDate) => self.show_month(id),
            (T::DatePicker, p::SelectedDate) => {
                self.show_picked(id);
                self.notify(Event::DateChanged, id);
            }
            (T::TimePicker, p::SelectedTime) => {
                self.show_picked(id);
                self.notify(Event::TimeChanged, id);
            }
            (T::DatePicker | T::TimePicker, p::PlaceholderText) => self.show_picked(id),
            (T::ColorPicker, p::PickedColor) => {
                self.show_color(id);
                self.notify(Event::ColorChanged, id);
            }
            (T::ComboBox | T::AutoSuggestBox, p::Text) => {
                self.show_typed(id);
                self.notify(Event::TextChanged, id);
            }
            (T::ComboBox, p::SelectionBoxItem) => {
                let text = new.text();
                let typed = self.text(id, p::Text).to_lowercase() == text.to_lowercase();
                if self.flag(id, p::IsEditable) && !new.is_null() && !typed {
                    // Строка пришла из модели, но вписал её пользователь: в модель она вернётся.
                    let from_model = std::mem::replace(&mut self.from_model, false);
                    self.set(id, p::Text, Value::Text(text));
                    self.from_model = from_model;
                }
            }
            (T::SplitView, p::Pane) => self.settle_home(id, p::Pane),
            (T::SplitView, p::IsPaneOpen | p::DisplayMode | p::OpenPaneLength | p::CompactPaneLength) => {
                self.show_pane(id);
            }
            (T::NavigationView, p::Content) => {
                self.settle_home(id, p::Content);
                self.selection_changed(id);
            }
            (T::NavigationViewItem, p::Page) => {
                self.settle_home(id, p::Page);
                if let Some((owner, _)) = self.row_of(id) {
                    self.selection_changed(owner);
                }
            }
            (T::InfoBar, p::IsOpen) if !new.is_true() => self.notify(Event::Closed, id),
            (T::ContentDialog, p::IsOpen) => {
                let on = new.is_true();
                self.notify(if on { Event::Opened } else { Event::Closed }, id);
                if on {
                    self.input.dialog_opened = Some(id);
                } else if self.input.focus.is_some_and(|f| self.exists(f) && self.is_inside(f, id)) {
                    self.clear_focus();
                }
            }
            _ => {}
        }
    }

    /// Изменилась часть составного контрола: её менял пользователь.
    pub(crate) fn part_changed(&mut self, id: NodeId, prop: Prop, new: &Value) {
        let watched = matches!(
            (self[id].ty, prop),
            (T::TextBox, p::Text) | (T::ListBox, p::SelectedIndex) | (T::Calendar, p::SelectedDate)
        );
        if !watched || self.loading > 0 {
            return;
        }
        let Some((owner, name)) = self.part_of(id) else { return };
        match (self[owner].ty, &*name) {
            (T::ComboBox | T::AutoSuggestBox, "Input") => {
                let text = new.text();
                if self.text(owner, p::Text) != text {
                    self.set(owner, p::Text, Value::Text(text));
                    // Подходящие строки ищутся, когда видна модель.
                    self.unsorted.push(owner);
                    self.layout_dirty = true;
                }
            }
            (T::DatePicker, "Calendar") => {
                if self.text(owner, p::SelectedDate) != new.text() {
                    self.set(owner, p::SelectedDate, Value::Text(new.text()));
                }
            }
            (T::TimePicker, "Hours" | "Minutes") => {
                let index = |tree: &Self, name: &str| {
                    tree.part(owner, name).map_or(-1.0, |n| tree.number(n, p::SelectedIndex)).max(0.0)
                };
                let step = self.number(owner, p::MinuteIncrement).clamp(1.0, 60.0);
                let (h, m) = (index(self, "Hours"), index(self, "Minutes") * step);
                self.set(owner, p::SelectedTime, format!("{:02}:{:02}", h as u8, m as u8));
            }
            _ => {}
        }
    }

    // ---- нажатия на части ----

    /// Кнопка внутри составного контрола; `true` — обычного нажатия не будет.
    pub(crate) fn part_click(&mut self, id: NodeId) -> bool {
        if self[id].ty == T::CalendarDay {
            let day = self.text(id, p::Tag);
            let calendar = self.ancestors(id).find(|&n| self[n].ty == T::Calendar);
            if let Some(calendar) = calendar {
                self.pick_day(calendar, &day);
            }
            return true;
        }
        let Some((owner, name)) = self.part_of(id) else { return false };
        match (self[owner].ty, &*name) {
            (T::Expander, "Toggle") => {
                let open = !self.flag(owner, p::IsExpanded);
                self.set(owner, p::IsExpanded, open);
            }
            (T::NumberBox, "Up" | "Down") => {
                self.commit_number(owner);
                let by = self.number(owner, p::SmallChange);
                self.step_number(owner, if &*name == "Up" { by } else { -by });
            }
            (T::Calendar, "Previous" | "Next" | "PreviousYear" | "NextYear") => {
                let months = match &*name {
                    "Previous" => -1,
                    "Next" => 1,
                    "PreviousYear" => -12,
                    _ => 12,
                };
                let shown = self.shown_month(owner).add_months(months);
                self.set(owner, p::DisplayDate, shown.to_string());
            }
            (T::Calendar, "Today") => {
                let today = Date::today().to_string();
                self.pick_day(owner, &today);
            }
            (T::AutoSuggestBox, "Search") => self.submit_query(owner),
            (T::NavigationView, "PaneToggle") => {
                let open = !self.flag(owner, p::IsPaneOpen);
                self.set(owner, p::IsPaneOpen, open);
            }
            (T::InfoBar, "Close") => self.set(owner, p::IsOpen, false),
            (T::ContentDialog, "Primary") => self.emit(Event::PrimaryButtonClick, owner, Details::default()),
            (T::ContentDialog, "Secondary") => self.emit(Event::SecondaryButtonClick, owner, Details::default()),
            (T::ContentDialog, "Cancel") => self.emit(Event::CloseButtonClick, owner, Details::default()),
            _ => return false,
        }
        true
    }

    /// Нажатие на часть, которая сама не кнопка; `true` — дальше оно не идёт.
    pub(crate) fn part_press(&mut self, id: NodeId) -> bool {
        let Some((owner, name)) = self.part_of(id) else { return false };
        if self[owner].ty == T::SplitView && &*name == "Shade" {
            self.set(owner, p::IsPaneOpen, false);
            return true;
        }
        false
    }

    /// Фокус ушёл из поля внутри составного контрола.
    pub(crate) fn part_lost(&mut self, id: NodeId) {
        let Some((owner, _)) = self.part_of(id) else { return };
        match self[owner].ty {
            T::NumberBox => self.commit_number(owner),
            T::ComboBox | T::AutoSuggestBox if self.flag(owner, p::IsDropDownOpen) => {
                self.open_combo(owner, false);
            }
            T::ColorPicker => self.commit_color(owner),
            _ => {}
        }
    }

    /// Клавиша в поле внутри составного контрола; `true` — поле её не увидит.
    pub(crate) fn part_key(&mut self, id: NodeId, key: Option<Key>, name: &str) -> bool {
        let Some((owner, _)) = self.part_of(id).filter(|_| self.edit(id).is_some()) else { return false };
        match (self[owner].ty, key) {
            (T::NumberBox, Some(Key::Enter)) => {
                self.commit_number(owner);
                self.select_all(id);
            }
            (T::NumberBox, Some(Key::Up | Key::Down)) => {
                self.commit_number(owner);
                let by = self.number(owner, p::SmallChange);
                self.step_number(owner, if key == Some(Key::Up) { by } else { -by });
            }
            (T::NumberBox, _) if matches!(name, "PageUp" | "PageDown") => {
                self.commit_number(owner);
                let by = self.number(owner, p::LargeChange);
                self.step_number(owner, if name == "PageUp" { by } else { -by });
            }
            (T::ColorPicker, Some(Key::Enter)) => self.commit_color(owner),
            (T::ComboBox, Some(Key::Up | Key::Down)) => self.list_key(owner, key, name),
            (T::ComboBox | T::AutoSuggestBox, Some(Key::Escape)) if self.flag(owner, p::IsDropDownOpen) => {
                self.open_combo(owner, false);
            }
            (T::ComboBox, Some(Key::Enter)) if self.flag(owner, p::IsDropDownOpen) => self.open_combo(owner, false),
            (T::AutoSuggestBox, Some(Key::Up | Key::Down)) => self.next_suggestion(owner, key == Some(Key::Down)),
            (T::AutoSuggestBox, Some(Key::Enter)) => self.submit_query(owner),
            _ => return false,
        }
        true
    }

    // ---- число ----

    fn number_range(&self, id: NodeId) -> (f32, f32) {
        let (min, max) = (self.number(id, p::NumberMinimum), self.number(id, p::NumberMaximum));
        (min, max.max(min))
    }

    /// Возвращает число в границы; `true` — пришлось.
    fn fix_number(&mut self, id: NodeId) -> bool {
        let (min, max) = self.number_range(id);
        let value = self.number(id, p::Value);
        let fixed = if value.is_nan() { 0.0 } else { value }.max(min).min(max);
        if fixed != value {
            self.set(id, p::Value, fixed);
        }
        fixed != value
    }

    fn show_number(&mut self, id: NodeId) {
        let value = self.number(id, p::Value);
        let places = self.number(id, p::DecimalPlaces);
        let text = if places.is_nan() { value.to_string() } else { format!("{value:.*}", places.max(0.0) as usize) };
        self.set_part(id, "Input", p::Text, text);
    }

    fn step_number(&mut self, id: NodeId, by: f32) {
        // Через текст: иначе 0.1 + 0.2 даёт 0.3 с хвостом.
        let exact = |v: f32| v.to_string().parse::<f64>().unwrap_or(0.0);
        let sum = exact(self.number(id, p::Value)) + exact(by);
        let (min, max) = self.number_range(id);
        self.set(id, p::Value, (((sum * 1e6).round() / 1e6) as f32).max(min).min(max));
    }

    /// Набранное становится значением; непонятное заменяется прежним.
    fn commit_number(&mut self, id: NodeId) {
        let Some(input) = self.part(id, "Input") else { return };
        let text = self.text(input, p::Text).replace([' ', '\u{a0}'], "").replace(',', ".");
        if let Ok(value) = text.parse::<f32>()
            && value.is_finite()
        {
            let (min, max) = self.number_range(id);
            self.set(id, p::Value, value.max(min).min(max));
        }
        self.show_number(id);
    }

    // ---- календарь ----

    fn shown_month(&self, id: NodeId) -> Date {
        let parse = |prop| Date::parse(&self.text(id, prop));
        let date = parse(p::DisplayDate).or_else(|| parse(p::SelectedDate)).unwrap_or_else(Date::today);
        Date::new(date.year(), date.month(), 1).unwrap_or(date)
    }

    fn make_days(&mut self, id: NodeId) {
        let Some(panel) = self.part(id, "Days") else { return };
        if !self[panel].children.is_empty() {
            return;
        }
        self.loading += 1;
        let scope = Scope { level: Level::Local, templated: None, ..self[id].scope };
        for name in ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"] {
            let text = self.create(T::TextBlock, Some(panel), scope);
            self.put(text, p::Text, Level::Local, name.into(), None);
            self.put(text, p::FontSize, Level::Local, 12.0.into(), None);
            self.put(text, p::HorizontalAlignment, Level::Local, Value::Enum(1), None);
            self.put(text, p::VerticalAlignment, Level::Local, Value::Enum(1), None);
            self.finish(text);
            self[panel].children.push(text);
        }
        for _ in 0..42 {
            let day = self.create(T::CalendarDay, Some(panel), scope);
            self.finish(day);
            self[panel].children.push(day);
        }
        self.loading -= 1;
    }

    fn show_month(&mut self, id: NodeId) {
        let Some(panel) = self.part(id, "Days") else { return };
        let first = self.shown_month(id);
        let title = format!("{} {}", MONTHS[usize::from(first.month()) - 1], first.year());
        self.set_part(id, "Title", p::Text, title);
        let limit = |prop| Date::parse(&self.text(id, prop));
        let (min, max) = (limit(p::MinDate), limit(p::MaxDate));
        let selected = Date::parse(&self.text(id, p::SelectedDate));
        let (today, start) = (Date::today(), first.add_days(-i64::from(first.weekday())));
        let days: Vec<NodeId> = self[panel].children.iter().copied().skip(7).collect();
        // Дни меняются все разом: ни события, ни переходы не нужны.
        self.loading += 1;
        for (i, day) in days.into_iter().enumerate() {
            let date = start.add_days(i as i64);
            self.set(day, p::Tag, date.to_string());
            self.set(day, p::Content, date.day().to_string());
            self.set(day, p::IsToday, date == today);
            self.set(day, p::IsOutside, date.month() != first.month());
            self.set(day, p::IsSelected, selected == Some(date));
            self.set(day, p::IsEnabled, min.is_none_or(|m| date >= m) && max.is_none_or(|m| date <= m));
        }
        self.loading -= 1;
        self.layout_dirty = true;
    }

    fn pick_day(&mut self, calendar: NodeId, day: &str) {
        let Some(date) = Date::parse(day) else { return };
        let limit = |prop| Date::parse(&self.text(calendar, prop));
        if limit(p::MinDate).is_some_and(|m| date < m) || limit(p::MaxDate).is_some_and(|m| date > m) {
            return;
        }
        self.set(calendar, p::SelectedDate, date.to_string());
        if let Some((picker, _)) = self.part_of(calendar)
            && self[picker].ty == T::DatePicker
        {
            self.open_combo(picker, false);
        }
    }

    pub(crate) fn calendar_key(&mut self, id: NodeId, key: Option<Key>, name: &str) {
        let now = Date::parse(&self.text(id, p::SelectedDate)).unwrap_or_else(Date::today);
        let to = match (key, name) {
            (Some(Key::Left), _) => now.add_days(-1),
            (Some(Key::Right), _) => now.add_days(1),
            (Some(Key::Up), _) => now.add_days(-7),
            (Some(Key::Down), _) => now.add_days(7),
            (_, "PageUp") => now.add_months(-1),
            (_, "PageDown") => now.add_months(1),
            _ => return,
        };
        let limit = |prop| Date::parse(&self.text(id, prop));
        let to = limit(p::MinDate).map_or(to, |m| to.max(m));
        let to = limit(p::MaxDate).map_or(to, |m| to.min(m));
        self.set(id, p::SelectedDate, to.to_string());
    }

    // ---- дата и время в выпадающем поле ----

    fn make_times(&mut self, id: NodeId) {
        let step = self.number(id, p::MinuteIncrement).clamp(1.0, 60.0) as u8;
        let lists = [("Hours", (0..24).collect::<Vec<u8>>()), ("Minutes", (0..60).step_by(step.into()).collect())];
        for (name, values) in lists {
            let Some(list) = self.part(id, name) else { continue };
            let scope = Scope { level: Level::Local, templated: None, ..self[id].scope };
            let items: Vec<NodeId> = values
                .into_iter()
                .map(|v| {
                    let text = self.create(T::TextBlock, Some(list), scope);
                    self.put(text, p::Text, Level::Local, format!("{v:02}").into(), None);
                    self.finish(text);
                    text
                })
                .collect();
            self.adopt_children(list, p::Items, items);
        }
    }

    fn show_picked(&mut self, id: NodeId) {
        let (text, empty) = if self[id].ty == T::DatePicker {
            let date = Date::parse(&self.text(id, p::SelectedDate));
            if let Some(calendar) = self.part(id, "Calendar") {
                for prop in [p::MinDate, p::MaxDate] {
                    let limit = self.text(id, prop);
                    self.set(calendar, prop, Value::Text(limit));
                }
                // Части ставит программа: обратно в поле это не возвращается.
                self.loading += 1;
                self.set(calendar, p::SelectedDate, date.map(|d| d.to_string()).unwrap_or_default());
                self.loading -= 1;
            }
            (date.map(|d| d.shown()), date.is_none())
        } else {
            let time = parse_time(&self.text(id, p::SelectedTime));
            let step = self.number(id, p::MinuteIncrement).clamp(1.0, 60.0);
            self.loading += 1;
            let (h, m) = time.map_or((-1.0, -1.0), |(h, m)| (f32::from(h), (f32::from(m) / step).floor()));
            self.set_part(id, "Hours", p::SelectedIndex, h);
            self.set_part(id, "Minutes", p::SelectedIndex, m);
            self.loading -= 1;
            (time.map(|(h, m)| format!("{h:02}:{m:02}")), time.is_none())
        };
        let placeholder = self.text(id, p::PlaceholderText);
        let shown = text.map_or(Value::Text(placeholder), Value::from);
        self.put(id, p::ShownValue, Level::Local, shown, None);
        self.set_part(id, "Shown", p::Opacity, if empty { 0.6 } else { 1.0 });
    }

    pub(crate) fn picker_key(&mut self, id: NodeId, key: Option<Key>, name: &str) {
        let open = self.flag(id, p::IsDropDownOpen);
        match key {
            Some(Key::Enter | Key::Space) => self.open_combo(id, !open),
            Some(Key::Escape) if open => self.open_combo(id, false),
            _ if self[id].ty == T::DatePicker => {
                if let Some(calendar) = self.part(id, "Calendar") {
                    self.calendar_key(calendar, key, name);
                }
            }
            Some(Key::Up | Key::Down) => {
                let (h, m) = parse_time(&self.text(id, p::SelectedTime)).unwrap_or((12, 0));
                let step = self.number(id, p::MinuteIncrement).clamp(1.0, 60.0) as i32;
                let all = i32::from(h) * 60 + i32::from(m) + if key == Some(Key::Down) { step } else { -step };
                let all = all.rem_euclid(24 * 60);
                self.set(id, p::SelectedTime, format!("{:02}:{:02}", all / 60, all % 60));
            }
            _ => {}
        }
    }

    /// Список времени раскрыт: выбранное должно быть видно.
    pub(crate) fn dropped(&mut self, id: NodeId) {
        match self[id].ty {
            T::TimePicker => {
                for name in ["Hours", "Minutes"] {
                    if let Some(list) = self.part(id, name) {
                        let index = self.number(list, p::SelectedIndex);
                        if index >= 0.0 {
                            self.scroll_to_row(list, index as usize);
                            self.layout();
                        }
                    }
                }
            }
            T::DatePicker => {
                // Календарь открывается на выбранном месяце, а не где его бросили.
                if let Some(calendar) = self.part(id, "Calendar") {
                    let date = self.text(calendar, p::SelectedDate);
                    self.set(calendar, p::DisplayDate, Value::Text(date));
                }
            }
            T::ComboBox => {
                if let Some(input) = self.part(id, "Input").filter(|_| self.flag(id, p::IsEditable)) {
                    self.focus(input, false);
                }
            }
            _ => {}
        }
    }

    // ---- цвет ----

    fn color_of(&self, id: NodeId) -> u32 {
        match self.get(id, p::PickedColor) {
            Value::Brush(b) => match &*b {
                BrushLiteral::Solid(c) => *c,
                _ => 0xffff_ffff,
            },
            _ => 0xffff_ffff,
        }
    }

    /// Цвет в долях. У серого своего оттенка нет, поэтому прежний помнится отдельно.
    pub(crate) fn hsva(&self, id: NodeId) -> Hsva {
        let now = self.color_of(id);
        match &self[id].state {
            State::Color(kept) if argb(from_hsva(*kept)) == now => *kept,
            _ => to_hsva(now),
        }
    }

    fn show_color(&mut self, id: NodeId) {
        let hsva = self.hsva(id);
        self[id].state = State::Color(hsva);
        let c = self.color_of(id);
        let text = if c >> 24 == 255 { format!("#{:06X}", c & 0x00ff_ffff) } else { format!("#{c:08X}") };
        self.set_part(id, "Hex", p::Text, text);
        self.paint_dirty = true;
    }

    fn commit_color(&mut self, id: NodeId) {
        let Some(input) = self.part(id, "Hex") else { return };
        let text = self.text(input, p::Text);
        let text = if text.starts_with('#') { text.to_string() } else { format!("#{}", text.trim()) };
        if let Some(c) = rustxaml_markup::value::parse_color(&text) {
            let c = if self.flag(id, p::IsAlphaEnabled) { c } else { c | 0xff00_0000 };
            self.set(id, p::PickedColor, Value::Brush(Rc::new(BrushLiteral::Solid(c))));
        }
        self.show_color(id);
    }

    /// Мышь на поле цветов.
    pub(crate) fn pick_color(&mut self, field: NodeId, at: Point) {
        let Some(owner) = self[field].scope.templated.filter(|&o| self.exists(o) && self[o].ty == T::ColorPicker)
        else {
            return;
        };
        let r = self.window_rect(field);
        let x = ((at.x - r.x) / r.width.max(1.0)).clamp(0.0, 1.0);
        let y = ((at.y - r.y) / r.height.max(1.0)).clamp(0.0, 1.0);
        let mut c = self.hsva(owner);
        match self.option(field, p::Channel) {
            0 => (c[1], c[2]) = (x, 1.0 - y),
            1 => c[0] = x.min(0.999),
            _ => c[3] = x,
        }
        self[owner].state = State::Color(c);
        self.set(owner, p::PickedColor, from_hsva(c));
        // Цвет мог не измениться (чёрный с другим оттенком), а метка сдвинулась.
        self.paint_dirty = true;
    }

    // ---- своё значение и подсказки ----

    fn show_typed(&mut self, id: NodeId) {
        let text = self.text(id, p::Text);
        self.set_part(id, "Input", p::Text, Value::Text(text));
    }

    /// Текст строки списка по номеру в данных.
    fn row_text(&self, id: NodeId, index: usize, read: &Reader) -> String {
        if let State::Items(items) = &self[id].state
            && let Some(&item) = items.get(index)
        {
            return self.content_text(item).to_string();
        }
        let Some(place) = self.data_place(id, index) else { return String::new() };
        read(place.component, &place.path).map(|d| d.to_text()).unwrap_or_default()
    }

    /// Ищет строки, подходящие к набранному: модель видна только во время обновления привязок.
    pub(crate) fn match_typed(&mut self, id: NodeId, read: &Reader) {
        let typed = self.text(id, p::Text).to_lowercase();
        let count = self.item_count(id);
        if self[id].ty == T::ComboBox {
            let found = (0..count).find(|&i| self.row_text(id, i, read).to_lowercase() == typed);
            self.set(id, p::SelectedIndex, found.map_or(-1.0, |i| i as f32));
            return;
        }
        let order: Vec<usize> =
            (0..count).filter(|&i| typed.is_empty() || self.row_text(id, i, read).to_lowercase().contains(&typed)).collect();
        let any = !order.is_empty() && !typed.is_empty();
        self[id].order = Some(order);
        self.set(id, p::SelectedIndex, -1.0);
        if let Some(presenter) = self.presenter_of(id) {
            self.drop_rows(presenter);
        }
        let inside = self.part(id, "Input").is_some_and(|n| self.input.focus == Some(n));
        if inside && self.flag(id, p::IsDropDownOpen) != any {
            self.open_combo(id, any);
        }
        self.layout_dirty = true;
    }

    fn next_suggestion(&mut self, id: NodeId, forward: bool) {
        let count = self.view_count(id) as i64;
        if count == 0 {
            return;
        }
        let now = self.number(id, p::SelectedIndex);
        let at = if now < 0.0 { -1 } else { self.view_index(id, now as usize) as i64 };
        let to = if forward { (at + 1) % count } else { (at.max(0) + count - 1) % count };
        let source = self.source_index(id, to as usize);
        self.set(id, p::SelectedIndex, source as f32);
        if !self.flag(id, p::IsDropDownOpen) {
            self.open_combo(id, true);
        }
        self.scroll_to_row(id, source);
    }

    /// Подсказка выбрана мышью или клавишей.
    pub(crate) fn choose_suggestion(&mut self, id: NodeId, index: usize) {
        self.set(id, p::SelectedIndex, index as f32);
        let row = self.presenter_of(id).and_then(|q| {
            let view = self.view_index(id, index);
            self.rows(q)?.made.iter().find(|r| r.0 == view).map(|r| r.1)
        });
        if let Some(row) = row {
            // Набранное уже не ищется заново: выбор сделан.
            let text = self.first_text(row);
            self.set(id, p::Text, text);
        }
        self.open_combo(id, false);
        self.emit(Event::QuerySubmitted, id, Details::default());
    }

    pub(crate) fn first_text(&self, id: NodeId) -> String {
        let texts = self.subtree(id).into_iter().filter(|&n| self[n].ty == T::TextBlock);
        texts.map(|n| self.block_text(n).to_string()).find(|t| !t.is_empty()).unwrap_or_default()
    }

    fn submit_query(&mut self, id: NodeId) {
        let index = self.number(id, p::SelectedIndex);
        if index >= 0.0 && self.flag(id, p::IsDropDownOpen) {
            return self.choose_suggestion(id, index as usize);
        }
        self.open_combo(id, false);
        self.emit(Event::QuerySubmitted, id, Details::default());
    }

    // ---- панели и диалоги ----

    fn show_pane(&mut self, id: NodeId) {
        let open = self.flag(id, p::IsPaneOpen);
        let mode = self.option(id, p::DisplayMode);
        let (compact, overlay) = (mode >= 2, mode == 1 || mode == 3);
        let closed = if compact { self.number(id, p::CompactPaneLength) } else { 0.0 };
        let width = if open { self.number(id, p::OpenPaneLength) } else { closed };
        self.set_part(id, "PaneRoot", p::Width, width);
        let left = if overlay { closed } else { width };
        self.set_part(id, "Body", p::Margin, Value::Thickness([left, 0.0, 0.0, 0.0]));
        self.set_part(id, "Shade", p::Visibility, Value::Enum(u8::from(!(open && overlay))));
    }

    /// Боковое меню сворачивается, когда окно становится узким, и раскрывается обратно.
    pub(crate) fn resized(&mut self, id: NodeId, old: f32, new: f32) {
        if self[id].ty != T::NavigationView || self.option(id, p::PaneDisplayMode) != 0 {
            return;
        }
        let first = old == 0.0;
        if (first && new < NARROW) || (!first && (old < NARROW) != (new < NARROW)) {
            self.set(id, p::IsPaneOpen, new >= NARROW);
            self.layout_dirty = true;
        }
    }

    /// Открытый диалог, который не пускает к остальному окну.
    pub(crate) fn dialog(&self) -> Option<NodeId> {
        self.popups.iter().rev().find_map(|&q| {
            self.node(q)?.scope.templated.filter(|&o| self.exists(o) && self[o].ty == T::ContentDialog)
        })
    }

    /// Клавиши диалога: Esc и Enter.
    pub(crate) fn dialog_key(&mut self, key: Option<Key>) -> bool {
        let Some(id) = self.dialog() else { return false };
        // Сначала закрывается то, что раскрыто внутри диалога.
        let top = self.popups.last().and_then(|&q| self[q].scope.templated);
        if top != Some(id) {
            return false;
        }
        match key {
            Some(Key::Escape) => {
                self.emit(Event::CloseButtonClick, id, Details::default());
                true
            }
            Some(Key::Enter) => {
                let busy = self.input.focus.is_some_and(|f| {
                    self.exists(f)
                        && (self[f].ty.is(T::ButtonBase) || self[f].ty == T::RichTextBox || self.flag(f, p::AcceptsReturn))
                });
                let primary = self.part(id, "Primary").filter(|&n| {
                    !busy && self.option(n, p::Visibility) == 0 && self.is_enabled(n)
                });
                if let Some(primary) = primary {
                    self.clear_focus();
                    self.click(primary);
                }
                primary.is_some()
            }
            _ => false,
        }
    }

    /// Только что открытый диалог забирает фокус.
    pub(crate) fn focus_dialog(&mut self) {
        if let Some(id) = self.input.dialog_opened.take()
            && self.dialog() == Some(id)
        {
            self.clear_focus();
            self.move_focus(false);
        }
    }

    // ---- граница в Grid ----

    /// Двигает ли граница столбцы (а не строки).
    pub(crate) fn splits_columns(&self, id: NodeId) -> bool {
        match self.option(id, p::ResizeDirection) {
            1 => true,
            2 => false,
            _ => {
                let r = self[id].rect;
                r.width <= r.height
            }
        }
    }

    pub(crate) fn split_press(&mut self, id: NodeId) {
        let Some(grid) = self[id].parent.filter(|&q| self.exists(q) && self[q].ty == T::Grid) else { return };
        let columns = self.splits_columns(id);
        let (rows, cols) = self.grid_lines(grid);
        let lines = if columns { cols } else { rows };
        let at = self.number(id, if columns { p::GridColumn } else { p::GridRow }).max(0.0) as usize;
        let align = self.option(id, if columns { p::HorizontalAlignment } else { p::VerticalAlignment });
        let pair = match align {
            0 if at > 0 => (at - 1, at),
            2 => (at, at + 1),
            _ if at > 0 => (at - 1, at + 1),
            _ => return,
        };
        if pair.1 >= lines.len() {
            return;
        }
        let sizes = lines.iter().map(|l| l[1]).collect();
        self.input.split = Some(Split { grid, columns, pair, mouse: self.input.mouse, sizes });
    }

    pub(crate) fn split_drag(&mut self, split: &Split, to: Point) {
        if !self.exists(split.grid) {
            return;
        }
        let by = if split.columns { to.x - split.mouse.x } else { to.y - split.mouse.y };
        let prop = if split.columns { p::ColumnDefinitions } else { p::RowDefinitions };
        let Value::GridLengths(now) = self.get(split.grid, prop) else { return };
        let (a, b) = split.pair;
        let all = split.sizes[a] + split.sizes[b];
        let least = 24.0f32.min(all / 2.0);
        let first = (split.sizes[a] + by).clamp(least, all - least);
        let new = |i: usize| if i == a { first } else if i == b { all - first } else { split.sizes[i] };
        let star = |i: usize| matches!(now[i], GridLength::Star(_));
        let lengths: Vec<GridLength> = now
            .iter()
            .enumerate()
            .map(|(i, l)| match l {
                // Доли становятся равны нынешним точкам: соседние столбцы не дрогнут.
                GridLength::Star(_) if star(a) && star(b) => GridLength::Star(new(i).max(0.01)),
                GridLength::Star(_) => *l,
                _ if i == a || i == b => GridLength::Pixels(new(i)),
                _ => *l,
            })
            .collect();
        self.set(split.grid, prop, Value::GridLengths(lengths.into()));
    }

    pub(crate) fn split_key(&mut self, id: NodeId, key: Option<Key>) {
        let by = match (self.splits_columns(id), key) {
            (true, Some(Key::Left)) | (false, Some(Key::Up)) => -10.0,
            (true, Some(Key::Right)) | (false, Some(Key::Down)) => 10.0,
            _ => return,
        };
        self.split_press(id);
        if let Some(split) = self.input.split.take() {
            let to = Point::new(split.mouse.x + by, split.mouse.y + by);
            self.split_drag(&split, to);
        }
    }

    // ---- масштаб Viewbox ----

    /// Во сколько раз увеличено содержимое и где оно начинается.
    pub(crate) fn viewbox(&self, id: NodeId) -> ((f32, f32), (f32, f32)) {
        let Some(&child) = self[id].children.first() else { return ((1.0, 1.0), (0.0, 0.0)) };
        let (own, natural) = (self[id].rect, self[child].desired);
        let size = self.stretched(id, natural, (own.width, own.height));
        let k = (size.0 / natural.0.max(0.01), size.1 / natural.1.max(0.01));
        (k, ((own.width - size.0) / 2.0, (own.height - size.1) / 2.0))
    }

    /// Прямоугольник из координат содержимого `Viewbox` в его собственные.
    pub(crate) fn out_of_viewbox(&self, id: NodeId, r: Rect) -> Rect {
        let (k, at) = self.viewbox(id);
        Rect::new(at.0 + r.x * k.0, at.1 + r.y * k.1, r.width * k.0, r.height * k.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_survive_the_round_trip() {
        for c in [0xff00_0000u32, 0xffff_ffff, 0xffff_0000, 0xff00_78d4, 0x8012_3456, 0xff7f_7f7f, 0xffff_00ff] {
            assert_eq!(argb(from_hsva(to_hsva(c))), c, "{c:08X}");
        }
    }

    #[test]
    fn times_are_read() {
        assert_eq!(parse_time("9:05"), Some((9, 5)));
        assert_eq!(parse_time("0930"), Some((9, 30)));
        assert_eq!(parse_time("7"), Some((7, 0)));
        assert_eq!((parse_time("25:00"), parse_time("")), (None, None));
    }
}
