//! Шрифты и однострочная раскладка.

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Weight, Wrap};

pub const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT: f32 = 20.0;

#[cfg(windows)]
pub const FAMILY: Family<'static> = Family::Name("Segoe UI");
#[cfg(not(windows))]
pub const FAMILY: Family<'static> = Family::SansSerif;

/// Шрифты FossAi: TrueType системы, первым — шрифт интерфейса.
#[cfg(target_os = "freeos")]
pub const FOSSAI_FONTS: [&str; 4] = [
    "/usr/share/fonts/fossai/Inter.ttf",
    "/usr/share/fonts/fossai/DejaVuSans.ttf",
    "/usr/share/fonts/fossai/JetBrainsMono.ttf",
    "/usr/share/fonts/fossai/DejaVuSansMono.ttf",
];

/// Шрифты системы. В FossAi — её TrueType (Inter, DejaVu, JetBrains Mono) без поиска по
/// каталогам и fontconfig: ни памяти, ни времени на шрифты, которыми окно не пишет.
pub fn system_fonts() -> FontSystem {
    #[cfg(target_os = "freeos")]
    {
        let mut db = cosmic_text::fontdb::Database::new();
        for path in FOSSAI_FONTS {
            // Нет файла — шрифт просто не участвует; текст возьмёт следующий.
            let _ = db.load_font_file(path);
        }
        db.set_sans_serif_family("Inter");
        db.set_monospace_family("JetBrains Mono");
        db.set_serif_family("DejaVu Sans");
        FontSystem::new_with_locale_and_db("ru-RU".into(), db)
    }
    #[cfg(not(target_os = "freeos"))]
    FontSystem::new()
}

/// Шрифты и раскладка текста. Все размеры снаружи — в логических пикселях.
pub struct TextSystem {
    pub fonts: FontSystem,
    pub cache: SwashCache,
    /// Шрифт контрола, с которым сейчас работают: им измеряется и рисуется текст.
    pub style: FontStyle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontStyle {
    pub size: f32,
    pub bold: bool,
}

impl Default for FontStyle {
    fn default() -> Self {
        Self { size: FONT_SIZE, bold: false }
    }
}

impl Default for TextSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl TextSystem {
    pub fn new() -> Self {
        Self { fonts: system_fonts(), cache: SwashCache::new(), style: FontStyle::default() }
    }

    /// Раскладка в физических пикселях: `scale` — масштаб экрана.
    pub fn layout(&mut self, text: &str, scale: f32) -> Buffer {
        let metrics = Metrics::new(self.style.size * scale, self.line_height() * scale);
        let mut buffer = Buffer::new(&mut self.fonts, metrics);
        buffer.set_wrap(Wrap::None);
        buffer.set_size(None, None);
        let weight = if self.style.bold { Weight::BOLD } else { Weight::NORMAL };
        let attrs = Attrs::new().family(FAMILY).weight(weight);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        buffer
    }

    /// Высота строки текущего шрифта.
    pub fn line_height(&self) -> f32 {
        (self.style.size * LINE_HEIGHT / FONT_SIZE).round()
    }

    /// Горизонтальные позиции курсора: пары (байтовый индекс, x) по всем границам символов.
    /// Только для одной строки с письмом слева направо.
    pub fn caret_positions(&mut self, text: &str) -> Vec<(usize, f32)> {
        let buffer = self.layout(text, 1.0);
        let mut positions = vec![(0, 0.0)];
        for run in buffer.layout_runs() {
            for glyph in run.glyphs {
                let cluster = &text[glyph.start..glyph.end];
                let count = cluster.chars().count().max(1) as f32;
                for (n, (offset, ch)) in cluster.char_indices().enumerate() {
                    let end = glyph.start + offset + ch.len_utf8();
                    positions.push((end, glyph.x + glyph.w * (n as f32 + 1.0) / count));
                }
            }
        }
        positions.sort_by_key(|p| p.0);
        positions.dedup_by_key(|p| p.0);
        positions
    }

    pub fn width(&mut self, text: &str) -> f32 {
        self.layout(text, 1.0)
            .layout_runs()
            .map(|run| run.line_w)
            .fold(0.0, f32::max)
    }
}
