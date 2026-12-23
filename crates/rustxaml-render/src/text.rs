use std::ops::Range;

use cosmic_text::{
    Attrs, Buffer, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, LayoutGlyph, Metrics,
    Shaping, Style, SwashCache, Weight, Wrap,
};

/// Шрифты системы и кэш начертаний.
pub struct TextEngine {
    pub(crate) fonts: FontSystem,
    pub(crate) cache: SwashCache,
    /// Шрифт интерфейса этой системы.
    default_family: String,
    /// Найденные семейства: перебор всех шрифтов на каждую строку текста дорог.
    families: std::collections::HashMap<String, String>,
}

/// Первый установленный из списка становится шрифтом интерфейса.
const UI_FONTS: [&str; 10] = [
    "Segoe UI Variable Text",
    "Segoe UI Variable",
    "Segoe UI",
    "SF Pro Text",
    "Helvetica Neue",
    "Inter",
    "Noto Sans",
    "Ubuntu",
    "Cantarell",
    "DejaVu Sans",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlignment {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    /// Пустая строка — шрифт интерфейса системы. Через запятую — запасные варианты.
    pub family: String,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
    /// `None` — 1,43 размера шрифта, как в WinUI (14 → 20).
    pub line_height: Option<f32>,
    pub wrap: bool,
    /// Не поместившееся в строку заменяется многоточием.
    pub ellipsis: bool,
    pub align: TextAlignment,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            family: String::new(),
            size: 14.0,
            weight: 400,
            italic: false,
            line_height: None,
            wrap: false,
            ellipsis: false,
            align: TextAlignment::Left,
        }
    }
}

/// Кусок текста со своим начертанием.
#[derive(Clone, Debug, PartialEq)]
pub struct TextSpan {
    /// Длина в байтах; куски идут подряд.
    pub len: usize,
    /// Пусто — как у всего текста.
    pub family: String,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
}

/// Одна видимая строка.
#[derive(Clone, Debug)]
pub struct Line {
    /// Байты исходного текста без перевода строки.
    pub range: Range<usize>,
    pub top: f32,
    pub baseline: f32,
    pub height: f32,
    pub width: f32,
    /// Начало абзаца в тексте: позиции знаков отсчитываются от него.
    paragraph: usize,
    pub(crate) glyphs: Vec<LayoutGlyph>,
}

/// Разложенный текст в логических пикселях.
#[derive(Clone, Debug)]
pub struct TextLayout {
    pub lines: Vec<Line>,
    pub width: f32,
    pub height: f32,
    pub align: TextAlignment,
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEngine {
    pub fn new() -> Self {
        let fonts = rustforms_platform::text::system_fonts();
        let installed = |name: &str| {
            fonts.db().faces().any(|f| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)))
        };
        let default_family =
            UI_FONTS.iter().find(|n| installed(n)).map(|n| (*n).to_owned()).unwrap_or_default();
        Self { fonts, cache: SwashCache::new(), default_family, families: Default::default() }
    }

    /// Добавляет шрифт из файла (`.ttf`, `.otf`), например вложенного в программу.
    pub fn add_font(&mut self, data: Vec<u8>) {
        self.fonts.db_mut().load_font_data(data);
        self.families.clear();
    }

    fn family(&mut self, wanted: &str) -> String {
        if let Some(known) = self.families.get(wanted) {
            return known.clone();
        }
        let found = self.find_family(wanted);
        self.families.insert(wanted.to_owned(), found.clone());
        found
    }

    fn find_family(&self, wanted: &str) -> String {
        wanted
            .split(',')
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .find(|n| {
                self.fonts
                    .db()
                    .faces()
                    .any(|f| f.families.iter().any(|(name, _)| name.eq_ignore_ascii_case(n)))
            })
            .unwrap_or(&self.default_family)
            .to_owned()
    }

    /// Раскладывает текст; `max_width` ограничивает строку при переносе и многоточии.
    pub fn layout(&mut self, text: &str, style: &TextStyle, max_width: Option<f32>) -> TextLayout {
        self.layout_spans(text, style, &[], max_width)
    }

    /// То же, но куски текста могут отличаться шрифтом. Номер куска остаётся у каждого знака:
    /// по нему [`Scene::rich_text`](crate::Scene::rich_text) выбирает цвет.
    pub fn layout_spans(
        &mut self,
        text: &str,
        style: &TextStyle,
        spans: &[TextSpan],
        max_width: Option<f32>,
    ) -> TextLayout {
        let line_height =
            style.line_height.unwrap_or((style.size * 20.0 / 14.0).round()).max(1.0);
        let size = style.size.max(1.0);
        let family = self.family(&style.family);
        let family =
            if family.is_empty() { Family::SansSerif } else { Family::Name(family.as_str()) };
        let attrs = Attrs::new()
            .family(family)
            .weight(Weight(style.weight))
            .style(if style.italic { Style::Italic } else { Style::Normal });
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, line_height));
        buffer.set_wrap(if style.wrap { Wrap::WordOrGlyph } else { Wrap::None });
        if style.ellipsis && !style.wrap {
            buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
        }
        // Полпикселя запаса: измеренная ширина не должна сама вызвать перенос.
        let limit = max_width
            .filter(|w| w.is_finite() && (style.wrap || style.ellipsis))
            .map(|w| w.max(1.0) + 0.5);
        buffer.set_size(limit, None);
        if spans.is_empty() {
            buffer.set_text(text, &attrs, Shaping::Advanced, None);
        } else {
            let families: Vec<String> = spans
                .iter()
                .map(|s| if s.family.is_empty() { String::new() } else { self.family(&s.family) })
                .collect();
            let mut at = 0;
            let mut parts = Vec::with_capacity(spans.len());
            for (i, span) in spans.iter().enumerate() {
                let end = (at + span.len).min(text.len());
                let mut own = attrs
                    .clone()
                    .weight(Weight(span.weight))
                    .style(if span.italic { Style::Italic } else { Style::Normal })
                    .metadata(i);
                if !families[i].is_empty() {
                    own = own.family(Family::Name(&families[i]));
                }
                if span.size != style.size {
                    let own_size = span.size.max(1.0);
                    let height = style.line_height.unwrap_or((own_size * 20.0 / 14.0).round()).max(1.0);
                    own = own.metrics(Metrics::new(own_size, height));
                }
                parts.push((&text[at..end], own));
                at = end;
            }
            buffer.set_rich_text(parts, &attrs, Shaping::Advanced, None);
        }
        buffer.shape_until_scroll(&mut self.fonts, false);

        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        let mut lines: Vec<Line> = Vec::new();
        for run in buffer.layout_runs() {
            let paragraph = starts.get(run.line_i).copied().unwrap_or(text.len());
            let from = run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
            let to = run.glyphs.iter().map(|g| g.end).max().unwrap_or(0);
            let end = (paragraph + to).min(text.len());
            lines.push(Line {
                range: (paragraph + from).min(end)..end,
                top: run.line_top,
                baseline: run.line_y,
                height: run.line_height,
                width: run.line_w,
                paragraph,
                glyphs: run.glyphs.to_vec(),
            });
        }
        if lines.is_empty() {
            lines.push(Line {
                range: 0..0,
                top: 0.0,
                baseline: line_height * 0.8,
                height: line_height,
                width: 0.0,
                paragraph: 0,
                glyphs: Vec::new(),
            });
        }
        let width = lines.iter().map(|l| l.width).fold(0.0, f32::max);
        let height = lines.last().map_or(line_height, |l| l.top + l.height);
        TextLayout { lines, width, height, align: style.align }
    }
}

impl TextLayout {
    /// Сдвиг строки вправо в месте шириной `width`.
    pub fn offset(&self, line: &Line, width: f32) -> f32 {
        match self.align {
            TextAlignment::Left => 0.0,
            TextAlignment::Center => ((width - line.width) / 2.0).max(0.0),
            TextAlignment::Right => (width - line.width).max(0.0),
        }
    }

    /// Места, где может стоять курсор в строке: (байт текста, x от начала строки).
    pub fn stops(&self, line: usize, text: &str) -> Vec<(usize, f32)> {
        let line = &self.lines[line];
        let mut stops = vec![(line.range.start, 0.0)];
        for g in &line.glyphs {
            let (start, end) = (line.paragraph + g.start, line.paragraph + g.end);
            // У многоточия и подобных знаков нет своего места в тексте.
            let Some(cluster) = text.get(start..end) else { continue };
            let count = cluster.chars().count().max(1) as f32;
            for (n, (offset, ch)) in cluster.char_indices().enumerate() {
                let part = (n + 1) as f32 / count;
                let x = if g.level.is_rtl() { g.x + g.w * (1.0 - part) } else { g.x + g.w * part };
                stops.push((start + offset + ch.len_utf8(), x));
            }
        }
        stops.sort_by_key(|s| s.0);
        stops.dedup_by_key(|s| s.0);
        stops
    }

    /// Где на экране стоит часть текста: номер строки, x начала и конца от начала строки.
    pub fn stretches(&self, range: Range<usize>, text: &str) -> Vec<(usize, f32, f32)> {
        let mut out = Vec::new();
        for (i, line) in self.lines.iter().enumerate() {
            if line.range.end <= range.start || line.range.start >= range.end {
                continue;
            }
            let stops = self.stops(i, text);
            let at = |index: usize| stops.iter().rev().find(|s| s.0 <= index).map_or(0.0, |s| s.1);
            let (from, to) = (at(range.start.max(line.range.start)), at(range.end.min(line.range.end)));
            if to > from {
                out.push((i, from, to));
            }
        }
        out
    }

    /// Строка, в которой стоит курсор перед байтом `index`.
    pub fn line_at(&self, index: usize) -> usize {
        self.lines.iter().rposition(|l| l.range.start <= index).unwrap_or(0)
    }

    /// Положение курсора: x от начала строки и её номер.
    pub fn caret(&self, index: usize, text: &str) -> (f32, usize) {
        let line = self.line_at(index);
        let stops = self.stops(line, text);
        let x = stops.iter().rev().find(|s| s.0 <= index).map_or(0.0, |s| s.1);
        (x, line)
    }

    /// Ближайшее к точке место курсора.
    pub fn hit(&self, x: f32, y: f32, text: &str) -> usize {
        let line = self.lines.iter().rposition(|l| l.top <= y).unwrap_or(0);
        self.stops(line, text)
            .into_iter()
            .min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs()))
            .map_or(0, |s| s.0)
    }
}
