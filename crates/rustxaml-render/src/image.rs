use std::{
    cell::OnceCell,
    fmt, io,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

/// Один размер картинки: RGBA с умноженной прозрачностью.
pub(crate) struct Level {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Картинка PNG или JPEG.
pub struct Image {
    pub(crate) id: u64,
    /// Исходный размер и уменьшенные вдвое: иначе большая фотография в маленьком месте рябит.
    levels: Vec<OnceCell<Level>>,
    width: u32,
    height: u32,
}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Image({}×{})", self.width, self.height)
    }
}

impl Image {
    pub fn load(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::decode(&std::fs::read(path)?)
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        let image = image::load_from_memory(bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
            .into_rgba8();
        let (width, height) = image.dimensions();
        Ok(Self::from_rgba(width, height, image.into_raw()))
    }

    /// Из точек RGBA без умножения на прозрачность.
    pub fn from_rgba(width: u32, height: u32, mut data: Vec<u8>) -> Self {
        assert_eq!(data.len(), width as usize * height as usize * 4, "размер данных картинки");
        for p in data.as_chunks_mut::<4>().0 {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let count = 32 - width.min(height).max(1).leading_zeros();
        let levels: Vec<OnceCell<Level>> = (0..count).map(|_| OnceCell::new()).collect();
        let _ = levels[0].set(Level { width, height, data });
        Self { id: NEXT.fetch_add(1, Ordering::Relaxed), levels, width, height }
    }

    /// Точки RGBA без умножения на прозрачность.
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut data = self.level(0).data.clone();
        for p in data.as_chunks_mut::<4>().0 {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = (*c as u32 * 255).checked_div(a).unwrap_or(0).min(255) as u8;
            }
        }
        data
    }

    /// Размер в точках картинки.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Номер уменьшенной копии для показа шириной `target` физических точек.
    pub(crate) fn level_for(&self, target: f32) -> usize {
        let ratio = self.width as f32 / target.max(1.0);
        (ratio.max(1.0).log2().floor() as usize).min(self.levels.len() - 1)
    }

    pub(crate) fn level(&self, n: usize) -> &Level {
        self.levels[n].get_or_init(|| {
            let from = self.level(n - 1);
            let (width, height) = ((from.width / 2).max(1), (from.height / 2).max(1));
            let mut data = Vec::with_capacity((width * height * 4) as usize);
            for y in 0..height {
                for x in 0..width {
                    for c in 0..4 {
                        let at = |dx: u32, dy: u32| {
                            let px = (x * 2 + dx).min(from.width - 1);
                            let py = (y * 2 + dy).min(from.height - 1);
                            from.data[((py * from.width + px) * 4 + c) as usize] as u32
                        };
                        data.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
                    }
                }
            }
            Level { width, height, data }
        })
    }
}
