use std::fmt;
#[cfg(not(target_os = "freeos"))]
use std::{num::NonZeroU32, sync::Arc};

#[cfg(not(target_os = "freeos"))]
use softbuffer::Surface;
#[cfg(not(target_os = "freeos"))]
use winit::window::Window;

use crate::{
    Bitmap, Color, Image, Scene, TextEngine, cpu,
    encode::{Encoder, Instance, KIND_TEXTURE, Texture, image_mark},
};

#[derive(Clone, Debug)]
pub struct CanvasError(pub(crate) String);

impl fmt::Display for CanvasError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CanvasError {}

/// Чем рисовать.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Gpu,
    Cpu,
}

/// Фигуры, цвета градиентов, номер атласа и фон.
type Last = (Vec<Instance>, Vec<[u8; 4]>, u32, Color);

#[cfg(not(target_os = "freeos"))]
enum Target {
    #[cfg(feature = "gpu")]
    Gpu(Box<crate::gpu::Surface>),
    Cpu {
        surface: Surface<Arc<Window>, Arc<Window>>,
        frame: Bitmap,
        /// Прошлый кадр: с ним сравнивается новый.
        last: Option<Last>,
    },
}

#[cfg(not(target_os = "freeos"))]
/// Содержимое одного окна.
pub struct Canvas {
    window: Arc<Window>,
    target: Target,
    encoder: Encoder,
    #[cfg(feature = "gpu")]
    transparent: bool,
}

#[cfg(not(target_os = "freeos"))]
impl Canvas {
    /// Выбирает видеокарту, а если она недоступна — процессор. Переменная среды
    /// `RUSTXAML_RENDERER` со значением `cpu` или `gpu` задаёт выбор вручную.
    ///
    /// `transparent` — под содержимым виден фон окна, который рисует система.
    pub fn new(window: Arc<Window>, transparent: bool) -> Result<Self, CanvasError> {
        let target = Self::target(&window, transparent)?;
        Ok(Self {
            window,
            target,
            encoder: Encoder::new(),
            #[cfg(feature = "gpu")]
            transparent,
        })
    }

    fn target(window: &Arc<Window>, transparent: bool) -> Result<Target, CanvasError> {
        #[cfg(feature = "gpu")]
        {
            let wanted = std::env::var("RUSTXAML_RENDERER").unwrap_or_default();
            if wanted != "cpu" {
                match crate::gpu::Surface::new(window.clone(), transparent) {
                    Ok(surface) => return Ok(Target::Gpu(Box::new(surface))),
                    Err(e) if wanted == "gpu" => return Err(e),
                    Err(_) => {}
                }
            }
        }
        #[cfg(not(feature = "gpu"))]
        let _ = transparent;
        let fail = |e: softbuffer::SoftBufferError| CanvasError(e.to_string());
        let context = softbuffer::Context::new(window.clone()).map_err(fail)?;
        let surface = Surface::new(&context, window.clone()).map_err(fail)?;
        Ok(Target::Cpu {
            surface,
            frame: Bitmap { width: 0, height: 0, data: Vec::new() },
            last: None,
        })
    }

    pub fn backend(&self) -> Backend {
        match self.target {
            #[cfg(feature = "gpu")]
            Target::Gpu(_) => Backend::Gpu,
            Target::Cpu { .. } => Backend::Cpu,
        }
    }

    /// Чем рисуется окно — для окна «О программе» и отчётов об ошибках.
    pub fn description(&self) -> String {
        #[cfg(feature = "gpu")]
        if self.backend() == Backend::Gpu
            && let Some(name) = crate::gpu::describe()
        {
            return name;
        }
        "процессор".into()
    }

    /// Виден ли сквозь содержимое фон окна.
    pub fn is_transparent(&self) -> bool {
        match &self.target {
            #[cfg(feature = "gpu")]
            Target::Gpu(surface) => surface.is_transparent(),
            Target::Cpu { .. } => false,
        }
    }

    /// Рисует кадр. `clear` — цвет под содержимым.
    pub fn draw(
        &mut self,
        scene: &Scene,
        clear: Color,
        engine: &mut TextEngine,
    ) -> Result<(), CanvasError> {
        let scale = self.window.scale_factor() as f32;
        self.encoder.encode(scene, scale, engine);
        match &mut self.target {
            #[cfg(feature = "gpu")]
            Target::Gpu(surface) => {
                if !surface.draw(&mut self.encoder, premultiplied(clear)) {
                    // Драйвер обновился или видеокарта отключилась: подключаемся заново.
                    self.target = Self::target(&self.window, self.transparent)?;
                    self.window.request_redraw();
                }
            }
            Target::Cpu { surface, frame, last } => {
                let size = self.window.inner_size();
                let (Some(width), Some(height)) =
                    (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
                else {
                    return Ok(());
                };
                let encoder = &self.encoder;
                let key = (encoder.atlas.version, clear);
                let area = match last {
                    Some((instances, ramps, version, back))
                        if (frame.width, frame.height) == (size.width, size.height)
                            && *ramps == encoder.ramps
                            && (*version, *back) == key =>
                    {
                        match cpu::damage(instances, &encoder.instances, size.width, size.height) {
                            Some(area) => Some(area),
                            // Кадр тот же, но окно могли заслонить: показываем готовое.
                            None => Some(cpu::Area { left: 0, top: 0, right: 0, bottom: 0 }),
                        }
                    }
                    _ => None,
                };
                (frame.width, frame.height) = (size.width, size.height);
                cpu::render(encoder, premultiplied(Color { a: 255, ..clear }), frame, area);
                *last = Some((encoder.instances.clone(), encoder.ramps.clone(), key.0, key.1));
                let fail = |e: softbuffer::SoftBufferError| CanvasError(e.to_string());
                surface.resize(width, height).map_err(fail)?;
                let mut buffer = surface.buffer_mut().map_err(fail)?;
                for (target, p) in buffer.iter_mut().zip(frame.data.as_chunks::<4>().0) {
                    *target = u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]);
                }
                self.window.pre_present_notify();
                buffer.present().map_err(fail)?;
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "freeos")]
pub type Canvas = Plane;

/// Содержимое окна стола FossAi (и окна в памяти для проверок): кадр рисует процессор
/// прямо в поверхность окна, и только то, что изменилось с прошлого кадра.
pub struct Plane {
    encoder: Encoder,
    frame: Bitmap,
    last: Option<Last>,
}

impl Default for Plane {
    fn default() -> Self {
        Self::new()
    }
}

impl Plane {
    pub fn new() -> Self {
        Self { encoder: Encoder::new(), frame: Bitmap { width: 0, height: 0, data: Vec::new() }, last: None }
    }

    pub fn backend(&self) -> Backend {
        Backend::Cpu
    }

    pub fn description(&self) -> String {
        "процессор".into()
    }

    pub fn is_transparent(&self) -> bool {
        false
    }

    /// Рисует кадр `width × height` точек в `target` (строки подряд, по 4 байта: R,G,B,A при
    /// `rgb`, иначе B,G,R,A) - только то, что изменилось с прошлого кадра. Ответ -
    /// перерисованные прямоугольники `(x, y, w, h)`, пусто - кадр тот же.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_into(
        &mut self,
        scene: &Scene,
        clear: Color,
        engine: &mut TextEngine,
        scale: f32,
        (width, height): (u32, u32),
        target: &mut [[u8; 4]],
        rgb: bool,
    ) -> Vec<(u32, u32, u32, u32)> {
        if width == 0 || height == 0 || target.len() < width as usize * height as usize {
            return Vec::new();
        }
        self.encoder.encode(scene, scale, engine);
        let encoder = &self.encoder;
        let key = (encoder.atlas.version, clear);
        let damaged = match &self.last {
            Some((instances, ramps, version, back))
                if (self.frame.width, self.frame.height) == (width, height)
                    && *ramps == encoder.ramps
                    && (*version, *back) == key =>
            {
                let areas = cpu::damage_areas(instances, &encoder.instances, width, height);
                if areas.is_empty() {
                    return Vec::new();
                }
                Some(areas)
            }
            _ => None,
        };
        (self.frame.width, self.frame.height) = (width, height);
        let back = premultiplied(Color { a: 255, ..clear });
        let places = cpu::places(encoder);
        let areas = match damaged {
            Some(areas) => {
                for area in &areas {
                    cpu::render_with(encoder, &places, back, &mut self.frame, Some(*area));
                }
                areas
            }
            None => {
                cpu::render_with(encoder, &places, back, &mut self.frame, None);
                vec![cpu::Area { left: 0, top: 0, right: width as usize, bottom: height as usize }]
            }
        };
        self.last = Some((encoder.instances.clone(), encoder.ramps.clone(), key.0, key.1));
        let mut shown = Vec::new();
        for a in areas {
            let (left, top, right, bottom) = (a.left, a.top, a.right.min(width as usize), a.bottom.min(height as usize));
            if right <= left || bottom <= top {
                continue;
            }
            self.show((left, top, right, bottom), target, rgb);
            shown.push((left as u32, top as u32, (right - left) as u32, (bottom - top) as u32));
        }
        shown
    }

    /// Переносит часть кадра в окно.
    fn show(&self, (left, top, right, bottom): (usize, usize, usize, usize), target: &mut [[u8; 4]], rgb: bool) {
        let row = self.frame.width as usize;
        let source = self.frame.data.as_chunks::<4>().0;
        for y in top..bottom {
            let (from, to) = (y * row + left, y * row + right);
            for (out, p) in target[from..to].iter_mut().zip(&source[from..to]) {
                // Целыми словами, без ветвления на точку: так цикл идёт по несколько точек сразу.
                let v = u32::from_le_bytes(*p) | 0xFF00_0000;
                let v = if rgb { v } else { v & 0xFF00_FF00 | (v >> 16) & 0xFF | (v & 0xFF) << 16 };
                *out = v.to_le_bytes();
            }
        }
    }

    /// Меняет в готовом кадре одну картинку (график сдвинулся), не собирая кадр заново.
    /// `None` - так нельзя: её нет в кадре, поверх неё что-то лежит или она не точка в точку;
    /// тогда нужен обычный [`draw_into`](Self::draw_into).
    pub fn replace(
        &mut self,
        old: u64,
        new: &std::rc::Rc<Image>,
        target: &mut [[u8; 4]],
        rgb: bool,
    ) -> Option<(u32, u32, u32, u32)> {
        let (width, height) = (self.frame.width as usize, self.frame.height as usize);
        let last = self.last.as_mut()?;
        if target.len() < width * height || last.0.len() != self.encoder.instances.len() {
            return None;
        }
        let (n, batch) = self.encoder.batches.iter().enumerate().find_map(|(n, b)| match &b.texture {
            Texture::Image(image, 0) if image.id() == old => Some((n, b.range.clone())),
            _ => None,
        })?;
        let mark = |it: &Instance| it.place[2] == KIND_TEXTURE;
        let at = (batch.start as usize..batch.end as usize).find(|&i| mark(&self.encoder.instances[i]))?;
        let it = self.encoder.instances[at];
        let size = new.size();
        let (x, y) = cpu::exact_copy(&it, size.0 as usize, size.1 as usize).filter(|_| new.opaque)?;
        let seen = it.bounds();
        let [x0, y0, x1, y1] = seen.map(|v| v.max(0.0) as usize);
        let window = [x0, y0, x1.min(width), y1.min(height)];
        let [left, top, right, bottom] = cpu::overlap((x, y), (size.0 as usize, size.1 as usize), window);
        let covered = self.encoder.instances[at + 1..].iter().any(|other| {
            let b = other.bounds();
            b[0] < right as f32 && b[2] > left as f32 && b[1] < bottom as f32 && b[3] > top as f32
        });
        if covered {
            return None;
        }
        let extra = image_mark(new, 0);
        self.encoder.instances[at].extra = extra;
        last.0[at].extra = extra;
        self.encoder.batches[n].texture = Texture::Image(new.clone(), 0);
        if left >= right || top >= bottom {
            return Some((0, 0, 0, 0));
        }
        let frame = self.frame.data.as_chunks_mut::<4>().0;
        let source = new.points().as_chunks::<4>().0;
        for line in top..bottom {
            let from = ((line as isize - y) * size.0 as isize + left as isize - x) as usize;
            frame[line * width + left..line * width + right].copy_from_slice(&source[from..from + right - left]);
        }
        self.show((left, top, right, bottom), target, rgb);
        Some((left as u32, top as u32, (right - left) as u32, (bottom - top) as u32))
    }
}

fn premultiplied(color: Color) -> [f32; 4] {
    let a = color.a as f32 / 255.0;
    [color.r as f32 / 255.0 * a, color.g as f32 / 255.0 * a, color.b as f32 / 255.0 * a, a]
}

/// Рисует сцену в память без окна. Размеры — в физических пикселях.
pub fn render_offscreen(
    scene: &Scene,
    (width, height): (u32, u32),
    scale: f32,
    clear: Color,
    engine: &mut TextEngine,
    backend: Backend,
) -> Result<Bitmap, CanvasError> {
    let mut encoder = Encoder::new();
    encoder.encode(scene, scale, engine);
    match backend {
        #[cfg(feature = "gpu")]
        Backend::Gpu => {
            crate::gpu::offscreen(&mut encoder, premultiplied(clear), width.max(1), height.max(1))
        }
        #[cfg(not(feature = "gpu"))]
        Backend::Gpu => Err(CanvasError("программа собрана без отрисовки видеокартой".into())),
        Backend::Cpu => {
            let mut frame = Bitmap { width, height, data: Vec::new() };
            cpu::render(&encoder, premultiplied(clear), &mut frame, None);
            Ok(frame)
        }
    }
}
