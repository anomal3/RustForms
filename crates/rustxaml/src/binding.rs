//! Привязки: из модели в свойства и обратно.

use std::rc::Rc;

use rustxaml_markup::{
    schema::{Kind, PROPS, Prop, p},
    value::{Binding, Mode, Source, is_two_way, snake},
};

use crate::{
    data::{Data, Seg, format},
    tree::{Level, NodeId, Tree},
    value::{Place, Value},
};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum BindTarget {
    Prop(Prop, Level),
    /// Условие `DataTrigger`.
    Trigger { set: usize, trigger: usize, condition: usize, value: Rc<str> },
}

pub(crate) struct Bind {
    pub node: NodeId,
    pub target: BindTarget,
    pub binding: Rc<Binding>,
    /// Точное место в модели вместо пути от данных элемента.
    pub absolute: Option<Place>,
    /// Что было в модели в прошлый раз.
    last: Option<(Place, Data)>,
    /// `OneTime` уже прочитана.
    done: bool,
}

/// Изменение пользователя, которое надо записать в модель.
pub(crate) struct Outgoing {
    pub place: Place,
    pub value: Data,
    /// Поле ввода, где показать ошибку, если значение не подошло.
    pub node: NodeId,
    pub prop: Prop,
}

/// Чтение модели: чья она и путь в ней.
pub(crate) type Reader<'a> = dyn Fn(usize, &[Seg]) -> Option<Data> + 'a;
/// Свой преобразователь: значение и `ConverterParameter`.
pub type Converter = Rc<dyn Fn(&Data, &str) -> Data>;

impl Bind {
    pub fn new(node: NodeId, target: BindTarget, binding: Rc<Binding>) -> Self {
        Self { node, target, binding, absolute: None, last: None, done: false }
    }

    pub fn is_two_way(&self) -> bool {
        match self.target {
            BindTarget::Prop(prop, _) => match self.binding.mode {
                Mode::TwoWay => true,
                Mode::Default => is_two_way(prop),
                _ => false,
            },
            BindTarget::Trigger { .. } => false,
        }
    }
}

fn convert(name: &str, value: &Data, parameter: &str, own: &[(String, Converter)]) -> Option<Data> {
    if let Some((_, f)) = own.iter().find(|(n, _)| n == name) {
        return Some(f(value, parameter));
    }
    Some(match name {
        "Not" | "InverseBoolean" | "InverseBooleanConverter" => Data::Bool(!value.is_true()),
        "BoolToVisibility" | "BooleanToVisibilityConverter" => Data::Bool(value.is_true()),
        "InverseBoolToVisibility" => Data::Bool(!value.is_true()),
        "IsNull" => Data::Bool(matches!(value, Data::Null)),
        "IsNotNull" => Data::Bool(!matches!(value, Data::Null)),
        "Equals" => Data::Bool(value.to_text().eq_ignore_ascii_case(parameter)),
        "ToUpper" => Data::Text(value.to_text().to_uppercase().into()),
        "ToLower" => Data::Text(value.to_text().to_lowercase().into()),
        _ => return None,
    })
}

impl Data {
    fn negate(self) -> Data {
        Data::Bool(!self.is_true())
    }
}

impl Tree {
    /// Элемент, на который ссылается привязка к чужому свойству, и это свойство.
    fn bound_element(&self, bind: &Bind) -> Option<(NodeId, Prop)> {
        let node = match &bind.binding.source {
            Source::DataContext => return None,
            Source::Itself => bind.node,
            Source::TemplatedParent => self[bind.node].scope.templated?,
            Source::Ancestor(ty) => {
                self.ancestors(bind.node).skip(1).find(|&n| self[n].ty.is(*ty))?
            }
            Source::Element(name) => {
                // Сначала части ближайшего шаблона, затем имена окна.
                let mut owner = self[bind.node].scope.templated;
                let mut found = None;
                while let Some(id) = owner.filter(|&o| self.exists(o)) {
                    found = self[id].parts.iter().find(|(n, _)| n == name).map(|(_, id)| *id);
                    if found.is_some() {
                        break;
                    }
                    owner = self[id].scope.templated;
                }
                found.or_else(|| {
                    let component = self[bind.node].scope.component;
                    self.names.get(&(component, snake(name))).copied()
                })?
            }
        };
        let node = Some(node).filter(|&n| self.exists(n))?;
        let Some(Seg::Field(field)) = bind.binding.path.first() else { return None };
        Some((node, self.prop_by_field(node, field)?))
    }

    /// Свойство по имени в стиле Rust: `is_checked`.
    pub(crate) fn prop_by_field(&self, node: NodeId, field: &str) -> Option<Prop> {
        let ty = self[node].ty;
        PROPS
            .iter()
            .position(|d| !d.attached && snake(d.name) == field && d.owners.iter().any(|&o| ty.is(o)))
            .map(|i| i as Prop)
            .or_else(|| {
                let user = self[node].user?;
                let own = self.context.custom.iter().position(|c| c.user == user && snake(&c.name) == field)?;
                Some(p::FIRST_CUSTOM + own as Prop)
            })
    }

    fn bind_place(&self, bind: &Bind) -> Place {
        if let Some(place) = &bind.absolute {
            return place.clone();
        }
        let mut place = (*self.place(bind.node)).clone();
        place.path.extend(bind.binding.path.iter().cloned());
        place
    }

    /// Переносит изменившиеся значения модели в свойства. `true` — что-то поменялось.
    pub fn update_bindings(&mut self, read: &Reader, converters: &[(String, Converter)]) -> bool {
        let mut changed = self.sort_grids(read);
        let mut i = 0;
        // Привязки добавляются по ходу: новые строки списка приносят свои.
        while i < self.binds.len() {
            if !self.exists(self.binds[i].node) {
                self.binds.swap_remove(i);
                continue;
            }
            changed |= self.update_bind(i, read, converters);
            i += 1;
        }
        changed
    }

    fn update_bind(&mut self, i: usize, read: &Reader, converters: &[(String, Converter)]) -> bool {
        let bind = &self.binds[i];
        if bind.done {
            return false;
        }
        let kind = match bind.target {
            BindTarget::Prop(prop, _) => self.context.kind(prop),
            BindTarget::Trigger { .. } => Kind::Text,
        };
        if kind == Kind::Command {
            return false;
        }
        let from_element = bind.binding.source != Source::DataContext;
        let (place, data, direct) = if from_element {
            let Some((node, prop)) = self.bound_element(bind) else {
                let source = format!("{:?}", bind.binding.source);
                self.warn(format!("привязка: не найден источник {source}"));
                return false;
            };
            let value = self.get(node, prop);
            (Place::root(), value.to_data(), Some((value, self.context.kind(prop))))
        } else {
            let place = self.bind_place(bind);
            let data = read(place.component, &place.path);
            if data.is_none() {
                let path: String = place
                    .path
                    .iter()
                    .map(|s| match s {
                        Seg::Field(f) => format!(".{f}"),
                        Seg::Index(i) => format!("[{i}]"),
                    })
                    .collect();
                self.warn(format!("привязка: в модели нет `{}`", path.trim_start_matches('.')));
            }
            (place, data.unwrap_or(Data::Null), None)
        };
        let bind = &mut self.binds[i];
        let now = (place, data);
        // Сложные значения (кисти) данными не сравнить, поэтому они переносятся всегда.
        let plain = direct.as_ref().is_none_or(|(v, _)| v.to_data() != Data::Null || v.is_null());
        if plain && bind.last.as_ref() == Some(&now) {
            return false;
        }
        bind.last = Some(now.clone());
        bind.done = bind.binding.mode == Mode::OneTime;
        let binding = bind.binding.clone();
        let (node, target) = (bind.node, bind.target.clone());
        let (place, mut data) = now;

        let untouched = !binding.negate && binding.converter.is_none() && binding.format.is_none();
        if binding.negate {
            data = data.negate();
        }
        if let Some(name) = &binding.converter {
            let parameter = binding.parameter.as_deref().unwrap_or("");
            match convert(name, &data, parameter, converters) {
                Some(value) => data = value,
                None => self.warn(format!("нет преобразователя `{name}`")),
            }
        }
        if data == Data::Null
            && let Some(fallback) = &binding.fallback
        {
            data = Data::Text(fallback.clone());
        } else if let Some(pattern) = &binding.format {
            data = Data::Text(format(pattern, &data).into());
        }

        match target {
            BindTarget::Trigger { set, trigger, condition, value } => {
                let met = data.to_text().eq_ignore_ascii_case(&value)
                    || (data == Data::Null && value.eq_ignore_ascii_case("{x:null}"));
                self.data_condition(node, set, (trigger, condition), met);
            }
            BindTarget::Prop(prop, level) => {
                let value = match direct {
                    Some((value, from)) if untouched && from == kind => Some(value),
                    _ => Value::from_data(kind, &place, &data),
                };
                let value = value.unwrap_or_else(|| self.default(prop));
                self.from_model = true;
                self.put(node, prop, level, value, None);
                self.from_model = false;
                self.editor_filled(node);
            }
        }
        true
    }

    /// Пользователь или код изменил свойство: отправляет значение в модель.
    pub(crate) fn send_back(&mut self, id: NodeId, prop: Prop, value: &Value) {
        let found = self.binds.iter().position(|b| {
            b.node == id && matches!(b.target, BindTarget::Prop(q, _) if q == prop) && b.is_two_way()
        });
        let Some(i) = found else { return };
        if self.binds[i].binding.on_lost_focus && self.input.focus == Some(id) {
            return;
        }
        self.push_back(i, value.to_data());
    }

    fn push_back(&mut self, i: usize, data: Data) {
        let bind = &self.binds[i];
        let BindTarget::Prop(prop, _) = bind.target else { return };
        let node = bind.node;
        let data = if bind.binding.negate { data.negate() } else { data };
        if bind.binding.source != Source::DataContext {
            if let Some((other, other_prop)) = self.bound_element(bind) {
                let kind = self.context.kind(other_prop);
                if let Some(value) = Value::from_data(kind, &Place::root(), &data) {
                    self.set(other, other_prop, value);
                }
            }
            return;
        }
        let place = self.bind_place(bind);
        self.outgoing.push(Outgoing { place, value: data, node, prop });
    }

    /// Поле потеряло фокус: отправляет то, что ждало этого момента.
    pub(crate) fn flush_on_lost_focus(&mut self, id: NodeId) {
        for i in 0..self.binds.len() {
            if self.binds[i].node == id
                && self.binds[i].binding.on_lost_focus
                && let BindTarget::Prop(prop, _) = self.binds[i].target
            {
                let data = self.get(id, prop).to_data();
                self.push_back(i, data);
            }
        }
    }

    /// Модель приняла значение: оно уже на экране, показывать его заново не нужно.
    pub(crate) fn accepted(&mut self, sent: &Outgoing, now: Option<Data>) {
        let matched = self.binds.iter().position(|b| {
            b.node == sent.node && matches!(b.target, BindTarget::Prop(q, _) if q == sent.prop)
        });
        if let Some(i) = matched
            && let Some(now) = now
        {
            self.binds[i].last = Some((sent.place.clone(), now));
        }
    }

    /// Привязка команды: место модели, от которого её искать, и имя.
    pub(crate) fn command(&self, id: NodeId) -> Option<Place> {
        let bind = self
            .binds
            .iter()
            .find(|b| b.node == id && matches!(b.target, BindTarget::Prop(p::Command, _)))?;
        Some(self.bind_place(bind))
    }

    pub(crate) fn commands(&self) -> Vec<(NodeId, Place)> {
        self.binds
            .iter()
            .filter(|b| matches!(b.target, BindTarget::Prop(p::Command, _)) && self.exists(b.node))
            .map(|b| (b.node, self.bind_place(b)))
            .collect()
    }
}

/// Где искать команду: сначала у самих данных, затем у всё более внешних.
pub(crate) fn command_paths(place: &Place) -> Vec<Vec<Seg>> {
    let Some((name, context)) = place.path.split_last() else { return Vec::new() };
    (0..=context.len())
        .rev()
        .map(|n| {
            let mut path = context[..n].to_vec();
            path.push(name.clone());
            path
        })
        .collect()
}
