//! Отрисовка RustXaml.
//!
//! Программа записывает кадр в [`Scene`]. Кодировщик превращает его в список одинаковых
//! записей («экземпляров»), а рисуют их видеокарта (`wgpu`) или процессор. Формулы фигур у
//! обоих одни и те же, поэтому результат совпадает.

mod canvas;
mod chart;
mod cpu;
mod encode;
#[cfg(feature = "gpu")]
mod gpu;
mod image;
mod path;
mod scene;
mod text;

pub use canvas::{Backend, Canvas, CanvasError, Plane, render_offscreen};
pub use chart::{Chart, ChartStyle};
pub use image::Image;
pub use path::{Path, PathError};
pub use rustforms_platform::geometry::{Color, Point, Rect};
pub use scene::{Brush, Radii, Scene, Sides, Stops, Transform};
pub use text::{Line, TextAlignment, TextEngine, TextLayout, TextSpan, TextStyle};

/// Готовый кадр: RGBA с умноженной на прозрачность яркостью, строка за строкой.
#[derive(Clone, Debug, PartialEq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl Bitmap {
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]]
    }

    pub fn to_png(&self) -> Vec<u8> {
        let mut straight = self.data.clone();
        for p in straight.as_chunks_mut::<4>().0 {
            let a = p[3] as u32;
            if a != 0 && a != 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        let mut out = std::io::Cursor::new(Vec::new());
        let encoder = ::image::codecs::png::PngEncoder::new(&mut out);
        ::image::ImageEncoder::write_image(
            encoder,
            &straight,
            self.width,
            self.height,
            ::image::ExtendedColorType::Rgba8,
        )
        .expect("запись PNG в память");
        out.into_inner()
    }
}
