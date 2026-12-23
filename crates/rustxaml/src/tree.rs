//! Дерево элементов: свойства с приоритетами, ресурсы, стили, триггеры, плавные переходы.

use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    ops::{Index, IndexMut},
    rc::Rc,
};

use rustxaml_markup::{
    Context, Element, Expr, Object,
    document::{Condition, Dictionary, Key, Set, Style, Template, Trigger},
    schema::{Kind, PROPS, Prop, T, p},
    value::{Binding, BrushLiteral},
};
use rustxaml_render::{Image, Rect, TextEngine};

use crate::{
    binding::{Bind, BindTarget, Outgoing},
    controls::State,
    events::Action,
    value::{Place, Value},
};

/// Номер элемента. Номер удалённого элемента не достаётся новому.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId {
    index: u32,
    generation: u32,
}

/// Кто задал значение; старший побеждает.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Level {
    Theme,
    ThemeTrigger,
    Style,
    /// Разметка внутри шаблона.
    Template,
    TemplateTrigger,
    StyleTrigger,
    Local,
}

#[derive(Clone, Debug)]
struct Slot {
    prop: Prop,
    level: Level,
    value: Value,
    /// Ключ ресурса, который ищется заново при смене темы.
    dynamic: Option<Rc<str>>,
}

#[derive(Clone, Debug)]
struct Animation {
    prop: Prop,
    from: Value,
    to: Value,
    start: f64,
    duration: f64,
    current: Value,
}

#[derive(Clone)]
enum TriggerSource {
    Style(Rc<Style>),
    Template(Rc<Template>),
}

impl TriggerSource {
    fn list(&self) -> &[Trigger] {
        match self {
            TriggerSource::Style(s) => &s.triggers,
            TriggerSource::Template(t) => &t.triggers,
        }
    }
}

struct TriggerSet {
    source: TriggerSource,
    level: Level,
    applied: Vec<(NodeId, Prop)>,
    /// Выполненные условия на данные модели: (триггер, условие).
    data: Vec<(usize, usize)>,
}

/// Кому принадлежит создаваемая разметка.
#[derive(Clone, Copy)]
pub(crate) struct Scope {
    /// Окно или свой контрол, методы которого вызывают события.
    pub component: usize,
    /// Контрол, чей это шаблон.
    pub templated: Option<NodeId>,
    pub level: Level,
}

pub(crate) struct Node {
    pub ty: T,
    pub user: Option<usize>,
    pub parent: Option<NodeId>,
    /// Кому элемент принадлежит, где бы он ни был показан: строке из разметки — список,
    /// содержимому вкладки — вкладка. Удаляется он только вместе с хозяином.
    pub home: Option<NodeId>,
    pub children: Vec<NodeId>,
    slots: Vec<Slot>,
    animations: Vec<Animation>,
    triggers: Vec<TriggerSet>,
    /// Свойство этого контрола → свойство части его шаблона.
    links: Vec<(Prop, NodeId, Prop)>,
    pub scope: Scope,
    /// Именованные части шаблона.
    pub parts: Vec<(Rc<str>, NodeId)>,
    pub handlers: Vec<(rustxaml_markup::schema::Event, Rc<str>)>,
    /// Данные для этого элемента и вложенных; `None` — как у внешнего.
    pub context: Option<Rc<Place>>,
    /// Данные только для вложенных: своя модель у своего контрола.
    pub inner_context: Option<Rc<Place>>,
    /// Файл и место тега — чтобы щелчок в просмотре нашёл его.
    pub origin: Option<(usize, usize, usize)>,
    /// Готов ли элемент перестраивать содержимое при изменении свойств.
    ready: bool,
    /// Команда недоступна.
    pub blocked: bool,
    /// Содержимое создано самим элементом, а не принято снаружи.
    pub generated: bool,

    /// Размер, который элемент попросил, вместе с Margin.
    pub desired: (f32, f32),
    /// Место внутри внешнего элемента.
    pub rect: Rect,
    /// Измерения этого прохода: сколько давали и сколько попросил.
    pub measured: Vec<((f32, f32), (f32, f32))>,
    pub pass: u64,
    /// Измерен заново, но ещё не расставлен: содержимое расставляется, даже если место прежнее.
    pub stale: bool,
    /// Номер строки на экране → номер в данных: после сортировки или отбора.
    pub order: Option<Vec<usize>>,
    /// Выбранные строки, если их может быть несколько.
    pub selected: Vec<usize>,
    /// Строка, от которой Shift отсчитывает выделение.
    pub anchor: usize,
    pub state: State,
}

impl Node {
    fn renumber(&mut self, fix: &impl Fn(&mut NodeId)) {
        self.parent.iter_mut().for_each(fix);
        self.home.iter_mut().for_each(fix);
        self.children.iter_mut().for_each(fix);
        self.scope.templated.iter_mut().for_each(fix);
        self.parts.iter_mut().for_each(|p| fix(&mut p.1));
        self.links.iter_mut().for_each(|l| fix(&mut l.1));
        for slot in &mut self.slots {
            if let Value::Node(n) = &mut slot.value {
                fix(n);
            }
        }
        for set in &mut self.triggers {
            set.applied.iter_mut().for_each(|a| fix(&mut a.0));
        }
        match &mut self.state {
            State::Items(items) => items.iter_mut().for_each(fix),
            State::Grid(grid) => grid.columns.iter_mut().for_each(fix),
            State::Rows(rows) => {
                rows.made.iter_mut().for_each(|r| fix(&mut r.1));
                rows.panel.iter_mut().for_each(fix);
            }
            _ => {}
        }
    }

    /// Элементы, которые лежат в свойствах: `Content`, `Header`.
    pub fn held(&self) -> Vec<NodeId> {
        self.slots
            .iter()
            .filter_map(|s| match s.value {
                Value::Node(n) => Some(n),
                _ => None,
            })
            .collect()
    }

    pub fn ready_off(&mut self) {
        self.ready = false;
    }

    pub fn ready_on(&mut self) {
        self.ready = true;
    }
}

struct Entry {
    generation: u32,
    node: Option<Box<Node>>,
}

pub(crate) struct Tree {
    entries: Vec<Entry>,
    free: Vec<u32>,
    pub root: Option<NodeId>,
    pub context: Context<'static>,
    defaults: Vec<Value>,
    /// Ресурсы программы, последние важнее.
    pub resources: Vec<Rc<Dictionary>>,
    pub theme: Rc<Dictionary>,
    /// Цвета системы: акцент и его оттенки.
    pub system: HashMap<&'static str, u32>,
    pub dark: bool,
    pub names: HashMap<(usize, String), NodeId>,
    pub binds: Vec<Bind>,
    pub queue: VecDeque<Action>,
    pub outgoing: Vec<Outgoing>,
    pub engine: Rc<RefCell<TextEngine>>,
    pub size: (f32, f32),
    pub scale: f32,
    /// Секунды от запуска.
    pub time: f64,
    pub layout_dirty: bool,
    /// Тексты, контуры и картинки, у которых сменилось только содержимое: раскладка идёт от них вверх,
    /// пока размер меняется, а не по всему окну (см. `Tree::soft_layout`).
    pub soft: Vec<NodeId>,
    /// Идёт такая частичная раскладка.
    pub softly: bool,
    /// Следующий `measure` - повтор прежнего вопроса самой частичной раскладкой.
    pub again: bool,
    pub paint_dirty: bool,
    /// Живые графики окна.
    pub charts: Vec<NodeId>,
    /// Графикам пришли новые значения.
    pub charts_fed: bool,
    /// Когда сдвинуть графики в следующий раз.
    pub next_chart: f64,
    /// Сдвинутые графики цикл окна переносит в кадр сам, без сборки кадра.
    pub direct_charts: bool,
    pub pass: u64,
    /// Идёт создание элементов: переходы и события не нужны.
    pub loading: u32,
    /// Значение пришло из модели и обратно не отправляется.
    pub from_model: bool,
    /// `SelectedIndex` меняется вместе с набором выбранных строк.
    pub choosing: bool,
    pub components: usize,
    /// Свои контролы, для которых ещё не созданы структуры Rust.
    pub new_components: Vec<NewComponent>,
    pub input: crate::input::InputState,
    /// Открытые `Popup`, верхний последний.
    pub popups: Vec<NodeId>,
    /// Таблицы, строки которых пора упорядочить.
    pub unsorted: Vec<NodeId>,
    /// Элементы, которым нужно событие `Loaded`.
    pub unloaded: Vec<NodeId>,
    /// Сообщения о неверных привязках и ресурсах; одинаковые не повторяются.
    pub warnings: Vec<String>,
    images: HashMap<String, Option<Rc<Image>>>,
    /// Файлы, вложенные в программу.
    pub assets: Vec<(String, &'static [u8])>,
    /// Где искать картинки, которых нет среди вложенных.
    pub folder: Option<std::path::PathBuf>,
    /// Номер окна для [`crate::Dispatcher`].
    pub key: usize,
    pub window: Option<crate::window::Native>,
    /// Окно свёрнуто: его никто не видит.
    pub minimized: bool,
    pub requests: Vec<crate::window_handle::Request>,
    /// Просьбы к страницам `WebView` и `MediaElement`.
    pub web_calls: Vec<(NodeId, crate::web::WebCall)>,
    pub timers: Vec<crate::window_handle::Timer>,
    pub last_timer: u64,
    /// Диалог закрыт с согласием.
    pub accepted: bool,
    /// Сквозь окно виден фон системы.
    pub backdrop: bool,
    /// Тема, о которой сообщило окно.
    pub forced_dark: Option<bool>,
}

pub(crate) struct NewComponent {
    pub node: NodeId,
    pub component: usize,
    /// Кто создаёт: окно или свой контрол, в чьей разметке он написан.
    pub parent: usize,
    pub name: String,
}

impl Index<NodeId> for Tree {
    type Output = Node;

    fn index(&self, id: NodeId) -> &Node {
        self.node(id).expect("элемент удалён")
    }
}

impl IndexMut<NodeId> for Tree {
    fn index_mut(&mut self, id: NodeId) -> &mut Node {
        let entry = &mut self.entries[id.index as usize];
        assert_eq!(entry.generation, id.generation, "элемент удалён");
        entry.node.as_mut().expect("элемент удалён")
    }
}

fn find_entry(dictionary: &Dictionary, key: &Key, dark: bool) -> Option<Object> {
    if let Some(e) = dictionary.entries.iter().find(|e| e.0 == *key) {
        return Some(e.1.clone());
    }
    let theme = if dark { &dictionary.dark } else { &dictionary.light };
    if let Some(found) = theme.as_ref().and_then(|d| find_entry(d, key, dark)) {
        return Some(found);
    }
    dictionary.merged.iter().rev().find_map(|d| find_entry(d, key, dark))
}

/// Замедление к концу, как у встроенных анимаций WinUI.
fn ease(t: f64) -> f32 {
    (1.0 - (1.0 - t).powi(3)) as f32
}

impl Tree {
    pub fn new(context: Context<'static>, theme: Rc<Dictionary>) -> Self {
        let defaults = PROPS
            .iter()
            .map(|d| {
                let empty = d.default.is_empty();
                match d.kind {
                    Kind::Text | Kind::Object if d.default.is_empty() => Value::Null,
                    _ if empty => Value::Null,
                    kind => Value::from(
                        &rustxaml_markup::value::parse_literal(kind, d.default)
                            .unwrap_or_else(|e| panic!("значение по умолчанию {}: {e}", d.name)),
                    ),
                }
            })
            .collect();
        Self {
            entries: Vec::new(),
            free: Vec::new(),
            root: None,
            context,
            defaults,
            resources: Vec::new(),
            theme,
            system: HashMap::new(),
            dark: false,
            names: HashMap::new(),
            binds: Vec::new(),
            queue: VecDeque::new(),
            outgoing: Vec::new(),
            engine: crate::host::engine(),
            size: (0.0, 0.0),
            scale: 1.0,
            time: 0.0,
            layout_dirty: true,
            soft: Vec::new(),
            softly: false,
            again: false,
            paint_dirty: true,
            charts: Vec::new(),
            charts_fed: false,
            next_chart: 0.0,
            direct_charts: false,
            pass: 0,
            loading: 0,
            from_model: false,
            choosing: false,
            components: 1,
            new_components: Vec::new(),
            input: Default::default(),
            popups: Vec::new(),
            unsorted: Vec::new(),
            unloaded: Vec::new(),
            warnings: Vec::new(),
            images: HashMap::new(),
            assets: Vec::new(),
            folder: None,
            key: 0,
            window: None,
            minimized: false,
            requests: Vec::new(),
            web_calls: Vec::new(),
            timers: Vec::new(),
            last_timer: 0,
            accepted: false,
            backdrop: false,
            forced_dark: None,
        }
    }

    pub fn warn(&mut self, message: String) {
        if !self.warnings.contains(&message) {
            self.warnings.push(message);
        }
    }

    pub fn node(&self, id: NodeId) -> Option<&Node> {
        let entry = self.entries.get(id.index as usize)?;
        (entry.generation == id.generation).then_some(entry.node.as_deref()).flatten()
    }

    pub fn exists(&self, id: NodeId) -> bool {
        self.node(id).is_some()
    }

    /// Новый элемент без свойств.
    pub fn create(&mut self, ty: T, parent: Option<NodeId>, scope: Scope) -> NodeId {
        let node = Box::new(Node {
            ty,
            user: None,
            parent,
            home: None,
            children: Vec::new(),
            slots: Vec::new(),
            animations: Vec::new(),
            triggers: Vec::new(),
            links: Vec::new(),
            scope,
            parts: Vec::new(),
            handlers: Vec::new(),
            context: None,
            inner_context: None,
            origin: None,
            ready: false,
            blocked: false,
            generated: false,
            desired: (0.0, 0.0),
            rect: Rect::default(),
            measured: Vec::new(),
            pass: 0,
            stale: true,
            order: None,
            selected: Vec::new(),
            anchor: 0,
            state: State::for_type(ty),
        });
        self.layout_dirty = true;
        let id = match self.free.pop() {
            Some(index) => {
                let entry = &mut self.entries[index as usize];
                entry.generation += 1;
                entry.node = Some(node);
                NodeId { index, generation: entry.generation }
            }
            None => {
                self.entries.push(Entry { generation: 0, node: Some(node) });
                NodeId { index: self.entries.len() as u32 - 1, generation: 0 }
            }
        };
        if ty == T::Chart {
            self.charts.push(id);
        }
        id
    }

    pub fn destroy(&mut self, id: NodeId) {
        let Some(node) = self.node(id) else { return };
        let mut inner = node.children.clone();
        // Содержимое может быть ещё не показано: оно живёт только в свойстве.
        inner.extend(node.held());
        let owned = node.state.owned();
        let entry = &mut self.entries[id.index as usize];
        entry.node = None;
        self.free.push(id.index);
        self.names.retain(|_, n| *n != id);
        self.popups.retain(|n| *n != id);
        self.input.forget(id);
        self.layout_dirty = true;
        for child in inner {
            match self.node(child).and_then(|n| n.home).filter(|&h| self.exists(h)) {
                // Чужое возвращается хозяину.
                Some(home) => self[child].parent = Some(home),
                None => self.destroy(child),
            }
        }
        for child in owned {
            self.destroy(child);
        }
    }

    /// Все живые элементы, в том числе не показанные: закрытые меню, невыбранные вкладки.
    pub fn everything(&self) -> Vec<NodeId> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.node.is_some())
            .map(|(i, e)| NodeId { index: i as u32, generation: e.generation })
            .collect()
    }

    /// Все элементы от этого вглубь.
    pub fn subtree(&self, id: NodeId) -> Vec<NodeId> {
        let mut all = vec![id];
        let mut i = 0;
        while i < all.len() {
            if let Some(node) = self.node(all[i]) {
                all.extend(node.children.iter().copied());
            }
            i += 1;
        }
        all
    }

    pub fn ancestors(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(Some(id), |&id| self.node(id)?.parent)
    }

    pub fn is_inside(&self, id: NodeId, ancestor: NodeId) -> bool {
        self.ancestors(id).any(|n| n == ancestor)
    }

    // ---- свойства ----

    pub fn default(&self, prop: Prop) -> Value {
        match self.defaults.get(prop as usize) {
            Some(value) => value.clone(),
            None => Value::from(&self.context.custom[(prop - p::FIRST_CUSTOM) as usize].default),
        }
    }

    fn slot(&self, id: NodeId, prop: Prop) -> Option<&Slot> {
        self[id].slots.iter().filter(|s| s.prop == prop).max_by_key(|s| s.level)
    }

    /// Задано ли свойство самому элементу.
    pub fn is_set(&self, id: NodeId, prop: Prop) -> bool {
        self.slot(id, prop).is_some()
    }

    /// Команда стала доступной или недоступной.
    pub fn enabled_changed(&mut self, id: NodeId) {
        self.paint_dirty = true;
        for n in self.subtree(id) {
            self.check_triggers(n, p::IsEnabled);
        }
    }

    /// Продолжает нумерацию прежнего дерева: его ручки не подойдут к новым элементам.
    pub fn inherit_numbers(&mut self, old: &Tree) {
        let next = old.entries.iter().map(|e| e.generation).max().unwrap_or(0) + 1;
        let fix = |id: &mut NodeId| id.generation += next;
        for entry in &mut self.entries {
            entry.generation += next;
            let Some(node) = &mut entry.node else { continue };
            node.renumber(&fix);
        }
        self.root.iter_mut().for_each(fix);
        self.names.values_mut().for_each(fix);
        self.binds.iter_mut().for_each(|b| fix(&mut b.node));
        self.popups.iter_mut().for_each(fix);
        self.charts.iter_mut().for_each(fix);
        self.unloaded.iter_mut().for_each(fix);
        self.new_components.iter_mut().for_each(|c| fix(&mut c.node));
        // События создания относятся к номерам до сдвига.
        self.queue.clear();
        self.outgoing.clear();
    }

    pub fn is_enabled(&self, id: NodeId) -> bool {
        self.ancestors(id).all(|n| {
            !self[n].blocked && self.slot(n, p::IsEnabled).is_none_or(|s| match s.value {
                Value::Link(prop) => {
                    self[n].scope.templated.is_none_or(|t| !self.exists(t) || self.get(t, prop).is_true())
                }
                ref value => value.is_true(),
            })
        })
    }

    /// Значение, которое видно сейчас, с учётом плавного перехода.
    pub fn get(&self, id: NodeId, prop: Prop) -> Value {
        match self[id].animations.iter().find(|a| a.prop == prop) {
            Some(animation) => animation.current.clone(),
            None => self.target(id, prop),
        }
    }

    /// Значение, к которому идёт переход.
    fn target(&self, id: NodeId, prop: Prop) -> Value {
        if prop == p::IsEnabled {
            return Value::Bool(self.is_enabled(id));
        }
        if let Some(slot) = self.slot(id, prop) {
            return match slot.value {
                Value::Link(from) => match self[id].scope.templated {
                    Some(owner) if self.exists(owner) => self.get(owner, from),
                    _ => self.default(prop),
                },
                ref value => value.clone(),
            };
        }
        let inherits = PROPS.get(prop as usize).is_some_and(|d| d.inherits());
        match self[id].parent {
            Some(parent) if inherits && self.exists(parent) => self.get(parent, prop),
            _ => self.default(prop),
        }
    }

    pub fn number(&self, id: NodeId, prop: Prop) -> f32 {
        self.get(id, prop).number()
    }

    pub fn flag(&self, id: NodeId, prop: Prop) -> bool {
        self.get(id, prop).is_true()
    }

    pub fn option(&self, id: NodeId, prop: Prop) -> u8 {
        self.get(id, prop).enumeration()
    }

    pub fn sides(&self, id: NodeId, prop: Prop) -> [f32; 4] {
        self.get(id, prop).sides()
    }

    pub fn text(&self, id: NodeId, prop: Prop) -> Rc<str> {
        self.get(id, prop).text()
    }

    /// Меняет значение от имени программы или пользователя.
    pub fn set(&mut self, id: NodeId, prop: Prop, value: impl Into<Value>) {
        // Привязка из стиля строк остаётся главной: значение придёт к ней же через модель.
        let bound = self.binds.iter().find_map(|b| match b.target {
            BindTarget::Prop(q, level) if q == prop && b.node == id && b.is_two_way() => Some(level),
            _ => None,
        });
        self.put(id, prop, bound.unwrap_or(Level::Local), value.into(), None);
    }

    pub(crate) fn put(
        &mut self,
        id: NodeId,
        prop: Prop,
        level: Level,
        value: Value,
        dynamic: Option<Rc<str>>,
    ) {
        if !self.exists(id) {
            return;
        }
        let old = self.get(id, prop);
        if let Value::Link(from) = value
            && let Some(owner) = self[id].scope.templated
            && self.exists(owner)
        {
            self[owner].links.push((from, id, prop));
        }
        let slots = &mut self[id].slots;
        match slots.iter_mut().find(|s| s.prop == prop && s.level == level) {
            Some(slot) => {
                slot.value = value;
                slot.dynamic = dynamic;
            }
            None => slots.push(Slot { prop, level, value, dynamic }),
        }
        self.after(id, prop, old);
    }

    /// Убирает значение этого уровня: снова действует младшее.
    pub fn clear(&mut self, id: NodeId, prop: Prop, level: Level) {
        if !self.exists(id) || !self[id].slots.iter().any(|s| s.prop == prop && s.level == level) {
            return;
        }
        let old = self.get(id, prop);
        self[id].slots.retain(|s| !(s.prop == prop && s.level == level));
        self.after(id, prop, old);
    }

    /// Свойство могло измениться: запускает переход и обновляет всё зависимое.
    fn after(&mut self, id: NodeId, prop: Prop, old: Value) {
        let new = self.target(id, prop);
        let running = self[id].animations.iter().position(|a| a.prop == prop);
        if let Some(i) = running
            && self[id].animations[i].to == new
        {
            return;
        }
        if old == new && running.is_none() {
            return;
        }
        if let Some(i) = running {
            self[id].animations.remove(i);
        }
        if self.loading == 0 && prop != p::Transitions && self[id].ready {
            let transitions = self.slot(id, p::Transitions).map(|s| s.value.clone());
            if let Some(Value::Transitions(list)) = transitions
                && let Some(t) = list.iter().find(|t| t.prop == prop && t.duration > 0.0)
                && old.blend(&new, 0.5).is_some()
            {
                let start = self.time + f64::from(t.delay);
                let duration = f64::from(t.duration);
                let current = old.clone();
                self[id].animations.push(Animation {
                    prop,
                    from: old.clone(),
                    to: new.clone(),
                    start,
                    duration,
                    current,
                });
                self.paint_dirty = true;
            }
        }
        self.react(id, prop, &old, &new);
    }

    fn mark(&mut self, id: NodeId, prop: Prop) {
        // Сменились буквы, линия или картинка - остальные свойства те же: полная раскладка не нужна,
        // а у невидимого (закрытая страница) не нужны ни она, ни кадр - показ разложит всё.
        let ty = self[id].ty;
        // Новое значение графика сдвигает готовую картинку: см. `step_charts`.
        if ty == T::Chart && matches!(prop, p::ChartValues | p::ChartCount | p::ChartTop | p::ChartPeriod) {
            self.charts_fed = true;
            return;
        }
        let content = (prop == p::Text && ty == T::TextBlock && self[id].children.is_empty())
            || (prop == p::Data && ty == T::Path)
            || (prop == p::Source && ty == T::Image);
        if content && self[id].ready && self.loading == 0 {
            if !self.is_hidden(id) {
                self.paint_dirty = true;
                self.soft.push(id);
            }
            return;
        }
        self.paint_dirty = true;
        if PROPS.get(prop as usize).is_none_or(|d| d.affects_layout()) {
            self.layout_dirty = true;
        }
    }

    /// Скрыт ли элемент сам или вместе с внешним.
    pub(crate) fn is_hidden(&self, id: NodeId) -> bool {
        self.ancestors(id).any(|n| self.is_set(n, p::Visibility) && self.option(n, p::Visibility) == 1)
    }

    fn react(&mut self, id: NodeId, prop: Prop, old: &Value, new: &Value) {
        self.mark(id, prop);
        if self[id].ready {
            self.behave(id, prop, old, new);
        }
        if !self.exists(id) {
            return;
        }
        for (from, child, child_prop) in self[id].links.clone() {
            // Часть шаблона с собственным переходом запускает его сама.
            if from == prop && self.exists(child) {
                self.after(child, child_prop, old.clone());
            }
        }
        if prop == p::IsEnabled {
            for n in self.subtree(id) {
                self.check_triggers(n, prop);
            }
        } else {
            self.check_triggers(id, prop);
        }
        if self.loading == 0 && !self.from_model {
            self.send_back(id, prop, new);
        }
    }

    /// Двигает переходы; `true` — нужен ещё кадр.
    pub fn animate(&mut self) -> bool {
        let time = self.time;
        let mut running = false;
        let mut changed: Vec<(NodeId, Prop)> = Vec::new();
        for (index, entry) in self.entries.iter_mut().enumerate() {
            let Some(node) = &mut entry.node else { continue };
            if node.animations.is_empty() {
                continue;
            }
            let id = NodeId { index: index as u32, generation: entry.generation };
            node.animations.retain_mut(|a| {
                changed.push((id, a.prop));
                let t = (time - a.start) / a.duration;
                if t >= 1.0 {
                    return false;
                }
                if t > 0.0 {
                    a.current = a.from.blend(&a.to, ease(t)).unwrap_or_else(|| a.to.clone());
                }
                running = true;
                true
            });
        }
        for (id, prop) in changed {
            self.mark(id, prop);
        }
        running
    }

    // ---- ресурсы ----

    fn find(&self, from: Option<NodeId>, key: &Key) -> Option<Object> {
        let mut at = from;
        while let Some(id) = at {
            let node = self.node(id)?;
            if let Some(Value::Resources(d)) = self.slot(id, p::Resources).map(|s| &s.value)
                && let Some(found) = find_entry(d, key, self.dark)
            {
                return Some(found);
            }
            at = node.parent;
        }
        self.resources.iter().rev().find_map(|d| find_entry(d, key, self.dark))
    }

    /// Ресурс по имени, видимый из элемента.
    pub fn resource(&self, from: Option<NodeId>, key: &str) -> Option<Value> {
        self.resource_at(from, key, 0)
    }

    fn resource_at(&self, from: Option<NodeId>, key: &str, depth: u32) -> Option<Value> {
        if depth > 16 {
            return None; // ресурсы ссылаются друг на друга по кругу
        }
        let name = Key::Name(key.into());
        let object = self.find(from, &name).or_else(|| find_entry(&self.theme, &name, self.dark));
        let Some(object) = object else {
            let color = *self.system.get(key)?;
            return Some(Value::Brush(Rc::new(BrushLiteral::Solid(color))));
        };
        Some(match object {
            Object::Literal(literal) => Value::from(&literal),
            Object::Style(style) => Value::Style(style),
            Object::ControlTemplate(t) | Object::DataTemplate(t) => Value::Template(t),
            Object::Alias(other) => return self.resource_at(from, &other, depth + 1),
            Object::Tint { key, opacity } => match self.resource_at(from, &key, depth + 1)? {
                Value::Brush(b) => match &*b {
                    BrushLiteral::Solid(c) => {
                        let a = ((c >> 24) as f32 * opacity).round() as u32;
                        Value::Brush(Rc::new(BrushLiteral::Solid(a << 24 | c & 0x00ff_ffff)))
                    }
                    _ => Value::Brush(b),
                },
                other => other,
            },
            // Элемент живёт в одном месте, общим ресурсом он быть не может.
            Object::Element(_) => return None,
        })
    }

    /// Ищет заново все `{DynamicResource}`: сменилась тема или ресурсы.
    pub fn refresh_resources(&mut self) {
        if self.root.is_none() {
            return;
        }
        // Смена темы — мгновенная, без сотен переходов.
        self.loading += 1;
        for id in self.everything() {
            let slots: Vec<(Prop, Level, Rc<str>)> = match self.node(id) {
                Some(node) => node
                    .slots
                    .iter()
                    .filter_map(|s| Some((s.prop, s.level, s.dynamic.clone()?)))
                    .collect(),
                None => continue,
            };
            for (prop, level, key) in slots {
                if let Some(value) = self.resource(Some(id), &key) {
                    self.put(id, prop, level, value, Some(key));
                }
            }
        }
        self.loading -= 1;
        self.layout_dirty = true;
        self.paint_dirty = true;
    }

    // ---- создание из разметки ----

    pub fn instantiate(&mut self, element: &Rc<Element>, parent: Option<NodeId>, scope: Scope) -> NodeId {
        self.loading += 1;
        let id = self.create(element.ty, parent, scope);
        self[id].user = element.user;
        if !crate::theme::is_theme_file(element.file) {
            self[id].origin = Some((element.file, element.pos.offset, element.end));
        }
        self.fill(id, element, scope);
        self.finish(id);
        self.loading -= 1;
        self.unloaded.push(id);
        id
    }

    /// Переносит на элемент имя, обработчики и свойства из тега.
    fn fill(&mut self, id: NodeId, element: &Rc<Element>, scope: Scope) {
        if let Some(name) = &element.name {
            match scope.templated {
                Some(owner) if scope.level != Level::Local => {
                    if self.exists(owner) {
                        self[owner].parts.push((name.clone(), id));
                    }
                }
                _ => {
                    let key = (scope.component, rustxaml_markup::value::snake(name));
                    self.names.insert(key, id);
                }
            }
        }
        self[id].handlers = element.handlers.iter().map(|h| (h.event, h.method.clone())).collect();

        // Ресурсы и данные нужны остальным свойствам.
        let first = |s: &&Set| s.prop == p::Resources || s.prop == p::DataContext;
        for set in element.sets.iter().filter(first) {
            self.assign(id, set.prop, scope.level, &set.value, scope);
        }
        if let Some(user) = element.user {
            self.component(id, user, scope);
        }
        for set in element.sets.iter().filter(|s| !first(s)) {
            self.assign(id, set.prop, scope.level, &set.value, scope);
        }
    }

    /// Свой контрол: внутри него разметка из его файла и его собственные методы.
    fn component(&mut self, id: NodeId, user: usize, outer: Scope) {
        let Some(document) = self.context.users.get(user).and_then(|u| u.document.clone()) else {
            return;
        };
        let component = self.components;
        self.components += 1;
        let name = self.context.users[user].name.clone();
        self.new_components.push(NewComponent { node: id, component, parent: outer.component, name });
        let scope = Scope { component, templated: Some(id), level: Level::Local };
        for set in &document.root.sets {
            // Значения из тега, где контрол использован, важнее его собственных.
            self.assign(id, set.prop, Level::Template, &set.value, scope);
        }
    }

    /// Стиль, шаблон и содержимое — после того как известны все свойства.
    pub fn finish(&mut self, id: NodeId) {
        self.apply_styles(id);
        self[id].ready = true;
        self.build(id);
    }

    /// Задаёт свойство выражением из разметки.
    pub(crate) fn assign(&mut self, id: NodeId, prop: Prop, level: Level, value: &Expr, scope: Scope) {
        match value {
            Expr::Literal(literal) => self.put(id, prop, level, Value::from(literal), None),
            Expr::Null => self.put(id, prop, level, Value::Null, None),
            Expr::Template(from) => {
                // Внутри шаблона данных ближайший контрол — владелец самого шаблона.
                self.put(id, prop, level, Value::Link(*from), None);
            }
            Expr::Static(key) => match self.resource(Some(id), key) {
                Some(value) => self.put(id, prop, level, self.fitted(prop, value), None),
                None => self.warn(format!("нет ресурса `{key}`")),
            },
            Expr::Dynamic(key) => match self.resource(Some(id), key) {
                Some(value) => self.put(id, prop, level, self.fitted(prop, value), Some(key.clone())),
                None => self.warn(format!("нет ресурса `{key}`")),
            },
            Expr::Binding(binding) if self.context.kind(prop) == Kind::Binding => {
                self.put(id, prop, level, Value::Binding(binding.clone()), None);
            }
            Expr::Binding(binding) => self.bind(id, prop, level, binding),
            Expr::Transitions(list) => {
                self.put(id, prop, level, Value::Transitions(list.clone()), None);
            }
            Expr::Resources(d) => self.put(id, prop, level, Value::Resources(d.clone()), None),
            Expr::Object(object) => match object {
                Object::Element(element) => {
                    let child = self.instantiate(element, Some(id), Scope { level: scope.level, ..scope });
                    self.put(id, prop, level, Value::Node(child), None);
                }
                Object::Style(style) => self.put(id, prop, level, Value::Style(style.clone()), None),
                Object::ControlTemplate(t) | Object::DataTemplate(t) => {
                    self.put(id, prop, level, Value::Template(t.clone()), None);
                }
                Object::Literal(literal) => self.put(id, prop, level, Value::from(literal), None),
                Object::Alias(key) => self.assign(id, prop, level, &Expr::Static(key.clone()), scope),
                Object::Tint { key, opacity } => {
                    if let Some(Value::Brush(b)) = self.resource(Some(id), key)
                        && let BrushLiteral::Solid(c) = &*b
                    {
                        let a = ((c >> 24) as f32 * opacity).round() as u32;
                        let brush = BrushLiteral::Solid(a << 24 | c & 0x00ff_ffff);
                        self.put(id, prop, level, Value::Brush(Rc::new(brush)), None);
                    }
                }
            },
            Expr::Children(items) => {
                let created: Vec<NodeId> =
                    items.iter().map(|e| self.instantiate(e, Some(id), scope)).collect();
                self.adopt_children(id, prop, created);
            }
        }
    }

    /// Ресурс-число годится и для отступа: `<x:Double>` вместо `<Thickness>`.
    fn fitted(&self, prop: Prop, value: Value) -> Value {
        match (self.context.kind(prop), &value) {
            (Kind::Thickness, Value::Number(v)) => Value::Thickness([*v; 4]),
            (Kind::CornerRadius, Value::Number(v)) => Value::CornerRadius([*v; 4]),
            _ => value,
        }
    }

    pub(crate) fn bind(&mut self, id: NodeId, prop: Prop, level: Level, binding: &Rc<Binding>) {
        if prop == p::DataContext {
            // Контекст — это место в модели, а не копия значения.
            let outer = self[id].parent.map_or_else(Place::root, |parent| self.inner_place(parent));
            let mut path = outer.path.clone();
            path.extend(binding.path.iter().cloned());
            self[id].context = Some(Rc::new(Place { component: outer.component, path }));
            return;
        }
        self.binds.push(Bind::new(id, BindTarget::Prop(prop, level), binding.clone()));
    }

    /// Данные, от которых отсчитываются привязки элемента.
    pub fn place(&self, id: NodeId) -> Rc<Place> {
        let mut at = Some(id);
        let mut own = true;
        while let Some(n) = at {
            let Some(node) = self.node(n) else { break };
            if !own && let Some(inner) = &node.inner_context {
                return inner.clone();
            }
            if let Some(context) = &node.context {
                return context.clone();
            }
            own = false;
            at = node.parent;
        }
        Rc::new(Place::root())
    }

    /// Данные для вложенных в элемент.
    pub fn inner_place(&self, id: NodeId) -> Place {
        match &self[id].inner_context {
            Some(inner) => (**inner).clone(),
            None => (*self.place(id)).clone(),
        }
    }

    // ---- стили и триггеры ----

    /// Собирает цепочку `BasedOn`, от основы к самому стилю.
    fn chain(&self, id: NodeId, style: Rc<Style>) -> Vec<Rc<Style>> {
        let mut all = vec![style];
        while let Some(Expr::Static(key) | Expr::Dynamic(key)) = &all[all.len() - 1].based_on {
            match self.resource(Some(id), key) {
                Some(Value::Style(base)) if all.len() < 16 && !all.iter().any(|s| Rc::ptr_eq(s, &base)) => {
                    all.push(base);
                }
                _ => break,
            }
        }
        all.reverse();
        all
    }

    pub(crate) fn apply_styles(&mut self, id: NodeId) {
        let ty = self[id].ty;
        for level in [
            Level::Theme,
            Level::ThemeTrigger,
            Level::Style,
            Level::TemplateTrigger,
            Level::StyleTrigger,
        ] {
            let props: Vec<Prop> =
                self[id].slots.iter().filter(|s| s.level == level).map(|s| s.prop).collect();
            for prop in props {
                self.clear(id, prop, level);
            }
        }
        self[id].triggers.clear();
        self.binds.retain(|b| {
            b.node != id
                || matches!(b.target, BindTarget::Prop(_, level) if level != Level::Style && level != Level::Theme)
        });

        // Кнопки на панели инструментов плоские, а черта между ними — стоячая.
        let on_bar = self[id].parent.is_some_and(|q| self.exists(q) && self[q].ty == T::ToolBar);
        let flat = match ty {
            T::Button | T::RepeatButton => "ToolBarButtonStyle",
            T::ToggleButton => "ToolBarToggleButtonStyle",
            T::Separator => "ToolBarSeparatorStyle",
            _ => "",
        };
        let mut theme = None;
        if on_bar && !flat.is_empty() {
            theme = find_entry(&self.theme, &Key::Name(flat.into()), self.dark);
        }
        let mut at = theme.is_none().then_some(ty);
        while let Some(t) = at {
            theme = find_entry(&self.theme, &Key::Type(t), self.dark);
            if theme.is_some() {
                break;
            }
            at = t.def().base;
        }
        if let Some(Object::Style(style)) = theme {
            self.apply_style(id, style, Level::Theme, Level::ThemeTrigger);
        }
        let own = match self.get(id, p::Style) {
            Value::Style(style) => Some(style),
            _ => match self.find(Some(id), &Key::Type(ty)) {
                Some(Object::Style(style)) => Some(style),
                _ => None,
            },
        };
        if let Some(style) = own {
            if !ty.is(style.target) {
                self.warn(format!("стиль для `{}` задан элементу `{}`", style.target.name(), ty.name()));
                return;
            }
            self.apply_style(id, style, Level::Style, Level::StyleTrigger);
        }
    }

    fn apply_style(&mut self, id: NodeId, style: Rc<Style>, level: Level, trigger: Level) {
        let scope = Scope { level, ..self[id].scope };
        for style in self.chain(id, style) {
            for set in &style.setters {
                self.assign(id, set.prop, level, &set.value, scope);
            }
            if !style.triggers.is_empty() {
                self.add_triggers(id, TriggerSource::Style(style), trigger);
            }
        }
    }

    fn add_triggers(&mut self, id: NodeId, source: TriggerSource, level: Level) {
        let set = self[id].triggers.len();
        for (i, trigger) in source.list().iter().enumerate() {
            for (k, condition) in trigger.conditions.iter().enumerate() {
                if let Condition::Data { binding, value } = condition {
                    let target = BindTarget::Trigger { set, trigger: i, condition: k, value: value.clone() };
                    self.binds.push(Bind::new(id, target, binding.clone()));
                }
            }
        }
        self[id].triggers.push(TriggerSet { source, level, applied: Vec::new(), data: Vec::new() });
        self.evaluate(id, set);
    }

    /// Условие на данные модели выполнилось или перестало.
    pub(crate) fn data_condition(&mut self, id: NodeId, set: usize, at: (usize, usize), met: bool) {
        let Some(triggers) = self[id].triggers.get_mut(set) else { return };
        let had = triggers.data.contains(&at);
        if had == met {
            return;
        }
        triggers.data.retain(|d| *d != at);
        if met {
            triggers.data.push(at);
        }
        self.evaluate(id, set);
    }

    fn check_triggers(&mut self, id: NodeId, prop: Prop) {
        let mentions = |node: &Node, part: Option<&str>| -> Vec<usize> {
            node.triggers
                .iter()
                .enumerate()
                .filter(|(_, t)| {
                    t.source.list().iter().flat_map(|t| &t.conditions).any(|c| {
                        matches!(c, Condition::Property { source, prop: q, .. }
                            if *q == prop && source.as_deref() == part)
                    })
                })
                .map(|(i, _)| i)
                .collect()
        };
        for set in mentions(&self[id], None) {
            self.evaluate(id, set);
        }
        if let Some(owner) = self[id].scope.templated
            && let Some(node) = self.node(owner)
            && !node.triggers.is_empty()
            && let Some((name, _)) = node.parts.iter().find(|(_, n)| *n == id)
        {
            for set in mentions(node, Some(name)) {
                self.evaluate(owner, set);
            }
        }
    }

    pub(crate) fn part(&self, id: NodeId, name: &str) -> Option<NodeId> {
        self[id].parts.iter().find(|(n, _)| **n == *name).map(|(_, id)| *id).filter(|&n| self.exists(n))
    }

    /// Применяет сработавшие триггеры набора и отменяет остальные.
    fn evaluate(&mut self, id: NodeId, set: usize) {
        let Some(triggers) = self[id].triggers.get(set) else { return };
        let (source, level) = (triggers.source.clone(), triggers.level);
        let data = triggers.data.clone();
        let mut wanted: Vec<(NodeId, &Set)> = Vec::new();
        for (i, trigger) in source.list().iter().enumerate() {
            let met = trigger.conditions.iter().enumerate().all(|(k, c)| match c {
                Condition::Data { .. } => data.contains(&(i, k)),
                Condition::Property { source, prop, value } => {
                    let node = match source {
                        Some(name) => self.part(id, name),
                        None => Some(id),
                    };
                    node.is_some_and(|n| {
                        let (now, wanted) = (self.target(n, *prop), Value::from(value));
                        // Незаданный текст и пустой — одно и то же.
                        now == wanted || (now.is_null() && wanted.is_null())
                    })
                }
            });
            if !met {
                continue;
            }
            for (part, set) in &trigger.setters {
                let node = match part {
                    Some(name) => self.part(id, name),
                    None => Some(id),
                };
                if let Some(node) = node {
                    wanted.retain(|(n, s)| !(*n == node && s.prop == set.prop));
                    wanted.push((node, set));
                }
            }
        }
        let applied: Vec<(NodeId, Prop)> = wanted.iter().map(|(n, s)| (*n, s.prop)).collect();
        let before = std::mem::replace(&mut self[id].triggers[set].applied, applied.clone());
        for (node, set) in wanted {
            let scope = Scope { level, ..self[node].scope };
            self.assign(node, set.prop, level, &set.value, scope);
        }
        for (node, prop) in before {
            if !applied.contains(&(node, prop)) {
                self.clear(node, prop, level);
            }
        }
    }

    // ---- шаблон ----

    /// Строит внутренности контрола по шаблону.
    pub(crate) fn apply_template(&mut self, id: NodeId, template: &Rc<Template>) {
        self.loading += 1;
        let scope = Scope {
            component: self[id].scope.component,
            templated: Some(id),
            level: Level::Template,
        };
        let root = self.instantiate(&template.root, Some(id), scope);
        self[id].children.push(root);
        if !template.triggers.is_empty() {
            self.add_triggers(id, TriggerSource::Template(template.clone()), Level::TemplateTrigger);
        }
        self.loading -= 1;
    }

    /// Триггеры шаблона данных: они принадлежат месту, где показаны данные.
    pub(crate) fn apply_data_triggers(&mut self, id: NodeId, template: &Rc<Template>) {
        self.add_triggers(id, TriggerSource::Template(template.clone()), Level::TemplateTrigger);
    }

    /// Готовит картинку из ресурсов программы или файла.
    pub fn load_image(&mut self, from: Option<&str>, path: &str) -> Option<Rc<Image>> {
        // Картинка, которую дала сама программа.
        if let Some(image) = self.images.get(path) {
            return image.clone();
        }
        let full = from.map_or_else(|| path.to_owned(), |f| rustxaml_markup::document::join(f, path));
        if let Some(image) = self.images.get(&full) {
            return image.clone();
        }
        let bytes = self.assets.iter().find(|a| a.0 == full).map(|a| a.1.to_vec());
        let bytes = bytes
            .or_else(|| std::fs::read(self.folder.as_ref()?.join(&full)).ok())
            .or_else(|| std::fs::read(&full).ok()).or_else(|| std::fs::read(path).ok());
        let image = bytes.and_then(|b| Image::decode(&b).ok()).map(Rc::new);
        self.images.insert(full, image.clone());
        image
    }

    /// Картинка под именем: `Source` с этим именем покажет её.
    pub fn add_image(&mut self, name: &str, image: Rc<Image>) {
        self.images.insert(name.to_owned(), Some(image));
    }

    /// Убирает всё, что построил шаблон.
    pub(crate) fn drop_template(&mut self, id: NodeId) {
        self[id].triggers.retain(|t| !matches!(t.source, TriggerSource::Template(_)));
        self[id].parts.clear();
        self[id].links.clear();
        for child in std::mem::take(&mut self[id].children) {
            self.destroy(child);
        }
    }

}

impl Place {
    pub(crate) fn root() -> Self {
        Self { component: 0, path: Vec::new() }
    }
}
