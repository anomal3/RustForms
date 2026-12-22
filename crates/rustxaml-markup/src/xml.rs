//! Разбор XML с точными местами каждого имени и значения.

use std::fmt;

/// Место в тексте. Строки и столбцы — с единицы, столбец в знаках.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pos {
    pub offset: usize,
    pub line: u32,
    pub column: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub pos: Pos,
    /// Сколько байтов подчеркнуть.
    pub len: usize,
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.pos.line, self.pos.column, self.message)
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Debug)]
pub struct Attribute {
    pub name: String,
    pub pos: Pos,
    pub value: String,
    /// Начало значения, без кавычки.
    pub value_pos: Pos,
}

#[derive(Clone, Debug)]
pub enum Content {
    Element(Tag),
    Text(String, Pos),
}

#[derive(Clone, Debug)]
pub struct Tag {
    pub name: String,
    /// Место имени, сразу после `<`.
    pub pos: Pos,
    pub attributes: Vec<Attribute>,
    pub content: Vec<Content>,
    /// Был ли пробел перед каждой частью содержимого и, последним, перед закрывающим тегом.
    pub gaps: Vec<bool>,
    /// Байт после закрывающего тега.
    pub end: usize,
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
    /// Байты, с которых начинаются строки.
    lines: Vec<usize>,
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')
}

impl Parser<'_> {
    fn pos(&self, offset: usize) -> Pos {
        let line = self.lines.partition_point(|&s| s <= offset) - 1;
        let column = self.text[self.lines[line]..offset].chars().count() + 1;
        Pos { offset, line: line as u32 + 1, column: column as u32 }
    }

    fn error<T>(&self, at: usize, len: usize, message: impl Into<String>) -> Result<T, Error> {
        Err(Error { pos: self.pos(at.min(self.text.len())), len, message: message.into() })
    }

    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn skip_space(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start().len();
    }

    /// Пропускает пробелы, комментарии и `<?xml ?>`.
    fn skip_misc(&mut self) -> Result<(), Error> {
        loop {
            self.skip_space();
            let (open, close) = if self.rest().starts_with("<!--") {
                (4, "-->")
            } else if self.rest().starts_with("<?") {
                (2, "?>")
            } else {
                return Ok(());
            };
            let Some(end) = self.rest()[open..].find(close) else {
                return self.error(self.at, open, format!("нет закрывающего `{close}`"));
            };
            self.at += open + end + close.len();
        }
    }

    fn name(&mut self) -> Result<String, Error> {
        let len = self.rest().find(|c| !is_name(c)).unwrap_or(self.rest().len());
        if len == 0 {
            return self.error(self.at, 1, "ожидалось имя");
        }
        let name = self.rest()[..len].to_owned();
        self.at += len;
        Ok(name)
    }

    fn decode(&self, raw: &str, at: usize) -> Result<String, Error> {
        if !raw.contains('&') {
            return Ok(raw.to_owned());
        }
        let mut out = String::new();
        let mut rest = raw;
        while let Some(i) = rest.find('&') {
            out.push_str(&rest[..i]);
            let from = at + (raw.len() - rest.len()) + i;
            let Some(end) = rest[i..].find(';') else {
                return self.error(from, 1, "знак & пишется как &amp;");
            };
            let entity = &rest[i + 1..i + end];
            let number = entity.strip_prefix('#').and_then(|n| {
                n.strip_prefix('x').map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())
            });
            match entity {
                "amp" => out.push('&'),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ => match number.and_then(char::from_u32) {
                    Some(c) => out.push(c),
                    None => return self.error(from, end + 1, format!("неизвестный знак `&{entity};`")),
                },
            }
            rest = &rest[i + end + 1..];
        }
        out.push_str(rest);
        Ok(out)
    }

    /// Вызывается сразу после `<`.
    fn tag(&mut self) -> Result<Tag, Error> {
        let start = self.at;
        let name = self.name()?;
        let pos = self.pos(start);
        let mut attributes: Vec<Attribute> = Vec::new();
        loop {
            self.skip_space();
            if self.rest().starts_with("/>") {
                self.at += 2;
                return Ok(Tag { name, pos, attributes, content: Vec::new(), gaps: Vec::new(), end: self.at });
            }
            if self.rest().starts_with('>') {
                self.at += 1;
                break;
            }
            if self.rest().is_empty() || self.rest().starts_with('<') {
                return self.error(start, name.len(), format!("тег `{name}` не закрыт знаком >"));
            }
            let at = self.at;
            let attribute = self.name()?;
            self.skip_space();
            if !self.rest().starts_with('=') {
                return self.error(at, attribute.len(), format!("у `{attribute}` нет значения"));
            }
            self.at += 1;
            self.skip_space();
            let quote = match self.rest().chars().next() {
                Some(q @ ('"' | '\'')) => q,
                _ => return self.error(self.at, 1, "значение пишется в кавычках"),
            };
            self.at += 1;
            let from = self.at;
            let Some(len) = self.rest().find(quote) else {
                return self.error(from - 1, 1, "нет закрывающей кавычки");
            };
            let raw = &self.text[from..from + len];
            if let Some(i) = raw.find('<') {
                // Почти всегда это забытая кавычка, а не знак в значении.
                return self.error(from + i, 1, "в значении знак < : не забыта ли кавычка?");
            }
            let value = self.decode(raw, from)?;
            self.at += len + 1;
            if attributes.iter().any(|a| a.name == attribute) {
                return self.error(at, attribute.len(), format!("`{attribute}` задано дважды"));
            }
            attributes.push(Attribute {
                name: attribute,
                pos: self.pos(at),
                value,
                value_pos: self.pos(from),
            });
        }

        let mut content = Vec::new();
        let mut gaps = Vec::new();
        let mut gap = false;
        loop {
            let from = self.at;
            let Some(len) = self.rest().find('<') else {
                return self.error(start, name.len(), format!("нет закрывающего </{name}>"));
            };
            let raw = &self.text[from..from + len];
            let space = |c: Option<char>| c.is_some_and(char::is_whitespace);
            gap |= space(raw.chars().next());
            if !raw.trim().is_empty() {
                gaps.push(std::mem::replace(&mut gap, space(raw.chars().next_back())));
                // Как в XAML: переносы и отступы сворачиваются в один пробел.
                let joined = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                let lead = raw.len() - raw.trim_start().len();
                content.push(Content::Text(self.decode(&joined, from)?, self.pos(from + lead)));
            }
            self.at += len;
            if self.rest().starts_with("<!--") {
                self.skip_misc()?;
            } else if self.rest().starts_with("</") {
                self.at += 2;
                let at = self.at;
                let closing = self.name()?;
                if closing != name {
                    let line = pos.line;
                    let message =
                        format!("закрывается </{closing}>, а открыт <{name}> (строка {line})");
                    return self.error(at, closing.len(), message);
                }
                self.skip_space();
                if !self.rest().starts_with('>') {
                    return self.error(self.at, 1, "ожидался знак >");
                }
                self.at += 1;
                gaps.push(gap);
                return Ok(Tag { name, pos, attributes, content, gaps, end: self.at });
            } else {
                self.at += 1;
                gaps.push(std::mem::take(&mut gap));
                content.push(Content::Element(self.tag()?));
            }
        }
    }
}

/// Разбирает документ с одним корневым тегом.
pub fn parse(text: &str) -> Result<Tag, Error> {
    let mut lines = vec![0];
    lines.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    let mut p = Parser { text, at: 0, lines };
    if text.starts_with('\u{feff}') {
        p.at = 3;
    }
    p.skip_misc()?;
    if !p.rest().starts_with('<') {
        return p.error(p.at, 1, "ожидался тег, например <Window>");
    }
    p.at += 1;
    let tag = p.tag()?;
    p.skip_misc()?;
    if !p.rest().is_empty() {
        return p.error(p.at, 1, "после корневого тега ничего быть не должно");
    }
    Ok(tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_and_entities() {
        let text = "<?xml version=\"1.0\"?>\n<A Имя='1 &lt; 2'>\n  <!-- x -->\n  <B/> текст\n  и ещё</A>";
        let a = parse(text).unwrap();
        assert_eq!((a.pos.line, a.pos.column), (2, 2));
        assert_eq!(a.attributes[0].value, "1 < 2");
        assert_eq!((a.attributes[0].value_pos.line, a.attributes[0].value_pos.column), (2, 9));
        assert!(matches!(&a.content[1], Content::Text(t, p) if t == "текст и ещё" && p.line == 4));
    }

    #[test]
    fn mistakes_point_at_the_right_place() {
        let at = |text: &str| parse(text).unwrap_err().to_string();
        assert_eq!(at("<A>\n  <B>\n</A>"), "3:3: закрывается </A>, а открыт <B> (строка 2)");
        assert_eq!(at("<A x=1/>"), "1:6: значение пишется в кавычках");
        assert_eq!(at("<A x='1' x='2'/>"), "1:10: `x` задано дважды");
        assert_eq!(at("<A x='1>\n<B y='2'/></A>"), "2:1: в значении знак < : не забыта ли кавычка?");
        assert_eq!(at("<A"), "1:2: тег `A` не закрыт знаком >");
    }
}
