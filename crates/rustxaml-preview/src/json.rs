//! Пример данных из файла `.design.json` вместо настоящей модели.

use rustxaml::{Bindable, Data, Seg};
use rustxaml_markup::value::snake;
use serde_json::Value;

pub struct Json(pub Value);

fn find<'a>(value: &'a Value, path: &[Seg]) -> Option<&'a Value> {
    let Some((first, rest)) = path.split_first() else { return Some(value) };
    let next = match (first, value) {
        // Имена принимаются и в стиле Rust, и как в разметке.
        (Seg::Field(name), Value::Object(map)) => {
            map.get(&**name).or_else(|| map.iter().find(|(k, _)| snake(k) == **name).map(|(_, v)| v))
        }
        (Seg::Index(i), Value::Array(items)) => items.get(*i),
        _ => None,
    };
    find(next?, rest)
}

fn find_mut<'a>(value: &'a mut Value, path: &[Seg]) -> Option<&'a mut Value> {
    let Some((first, rest)) = path.split_first() else { return Some(value) };
    let next = match (first, value) {
        (Seg::Field(name), Value::Object(map)) => {
            let key = map.keys().find(|k| **k == **name || snake(k) == **name)?.clone();
            map.get_mut(&key)
        }
        (Seg::Index(i), Value::Array(items)) => items.get_mut(*i),
        _ => None,
    };
    find_mut(next?, rest)
}

impl Bindable for Json {
    fn get(&self, path: &[Seg]) -> Option<Data> {
        if let Some((Seg::Field(name), list)) = path.split_last()
            && &**name == "count"
            && let Some(Value::Array(items)) = find(&self.0, list)
        {
            return Some(items.len().into());
        }
        Some(match find(&self.0, path)? {
            Value::Null => Data::Null,
            Value::Bool(v) => (*v).into(),
            Value::Number(v) => Data::Number(v.as_f64()?),
            Value::String(v) => v.as_str().into(),
            Value::Array(items) => Data::List(items.len()),
            Value::Object(_) => Data::Object,
        })
    }

    fn set(&mut self, path: &[Seg], value: Data) -> bool {
        let Some(place) = find_mut(&mut self.0, path) else { return false };
        *place = match value {
            Data::Bool(v) => v.into(),
            Data::Number(v) => v.into(),
            Data::Text(v) => v.to_string().into(),
            _ => return false,
        };
        true
    }

    fn call(&mut self, _: &[Seg], _: &Data) -> bool {
        true
    }

    fn can(&self, _: &[Seg]) -> Option<bool> {
        Some(true)
    }
}
