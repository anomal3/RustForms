//! Отрисовка видеокартой.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    mem::ManuallyDrop,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::{
    Bitmap,
    canvas::CanvasError,
    encode::{Encoder, Instance, RAMP, RAMPS, Texture},
};

/// Видеокарта и общее для всех окон.
pub(crate) struct Gpu {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    shader: wgpu::ShaderModule,
    frame_layout: wgpu::BindGroupLayout,
    texture_layout: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
    sampler: wgpu::Sampler,
    pipelines: RefCell<HashMap<wgpu::TextureFormat, Rc<wgpu::RenderPipeline>>>,
    transparent: bool,
    lost: Arc<AtomicBool>,
}

thread_local! {
    /// Живёт до конца программы: освобождать `wgpu` при завершении потока уже нельзя.
    static SHARED: RefCell<ManuallyDrop<Option<Rc<Gpu>>>> =
        const { RefCell::new(ManuallyDrop::new(None)) };
}

fn shared() -> Option<Rc<Gpu>> {
    SHARED.with_borrow(|s| (**s).clone())
}

fn share(gpu: &Rc<Gpu>) {
    SHARED.with_borrow_mut(|s| **s = Some(gpu.clone()));
}

fn error(e: impl std::fmt::Display) -> CanvasError {
    CanvasError(e.to_string())
}

/// Какие способы доступа к видеокарте пробовать, по порядку. В Windows первый — Direct3D 12:
/// только он умеет окна, сквозь которые виден фон системы.
fn backends() -> Vec<wgpu::Backends> {
    if let Some(chosen) = wgpu::Backends::from_env() {
        vec![chosen]
    } else if cfg!(windows) {
        vec![wgpu::Backends::DX12, wgpu::Backends::VULKAN]
    } else {
        vec![wgpu::Backends::PRIMARY]
    }
}

fn instance(backends: wgpu::Backends, transparent: bool) -> wgpu::Instance {
    let mut backend_options = wgpu::BackendOptions::from_env_or_default();
    if transparent {
        // Прозрачный фон окна в Direct3D 12 бывает только через слой композиции.
        backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
    }
    wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        flags: wgpu::InstanceFlags::empty(),
        memory_budget_thresholds: Default::default(),
        backend_options,
        display: None,
    })
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            multisampled: false,
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
        },
        count: None,
    }
}

fn buffer_entry(binding: u32, ty: wgpu::BufferBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

impl Gpu {
    fn new(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'static>>,
        transparent: bool,
    ) -> Result<Self, CanvasError> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            // Интерфейсу хватает встроенной видеокарты, батарея дороже.
            power_preference: wgpu::PowerPreference::from_env()
                .unwrap_or(wgpu::PowerPreference::LowPower),
            compatible_surface: surface,
            ..Default::default()
        }))
        .map_err(error)?;
        if adapter.get_info().device_type == wgpu::DeviceType::Cpu
            && std::env::var_os("RUSTXAML_RENDERER").is_none()
        {
            return Err(CanvasError("видеокарты нет, только её программная замена".into()));
        }
        let limits = wgpu::Limits {
            max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d.min(16384),
            ..wgpu::Limits::downlevel_defaults()
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("rustxaml"),
            required_limits: limits,
            ..Default::default()
        }))
        .map_err(error)?;
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        device.set_device_lost_callback(move |_, _| flag.store(true, Ordering::Relaxed));

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustxaml"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("кадр"),
            entries: &[
                buffer_entry(0, wgpu::BufferBindingType::Uniform),
                buffer_entry(1, wgpu::BufferBindingType::Storage { read_only: true }),
                texture_entry(2),
            ],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("текстура"),
            entries: &[
                texture_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rustxaml"),
            bind_group_layouts: &[Some(&frame_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            shader,
            frame_layout,
            texture_layout,
            layout,
            sampler,
            pipelines: RefCell::default(),
            transparent,
            lost,
        })
    }

    fn pipeline(&self, format: wgpu::TextureFormat) -> Rc<wgpu::RenderPipeline> {
        let mut pipelines = self.pipelines.borrow_mut();
        let make = || {
            Rc::new(self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("rustxaml"),
                layout: Some(&self.layout),
                vertex: wgpu::VertexState {
                    module: &self.shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            }))
        };
        pipelines.entry(format).or_insert_with(make).clone()
    }

    fn texture(&self, width: u32, height: u32) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    }

    /// Обновляет строки `y..y + height` текстуры.
    fn upload(&self, texture: &wgpu::Texture, y: u32, width: u32, height: u32, data: &[u8]) {
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
    }

    fn texture_group(&self, texture: &wgpu::Texture) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }
}

/// Данные кадров одного окна на видеокарте.
struct Frames {
    gpu: Rc<Gpu>,
    viewport: wgpu::Buffer,
    instances: wgpu::Buffer,
    ramps: wgpu::Texture,
    group: wgpu::BindGroup,
    atlas: Option<(u32, wgpu::Texture, wgpu::BindGroup)>,
    /// Картинки и кадр, в котором они были нужны последний раз.
    images: HashMap<(u64, usize), (wgpu::BindGroup, u64)>,
    frame: u64,
}

impl Frames {
    fn new(gpu: Rc<Gpu>) -> Self {
        let viewport = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("размер окна"),
            contents: &[0; 16],
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let ramps = gpu.texture(RAMP as u32, RAMPS as u32);
        let instances = Self::buffer(&gpu, 256);
        let group = Self::group(&gpu, &viewport, &instances, &ramps);
        Self {
            gpu,
            viewport,
            instances,
            ramps,
            group,
            atlas: None,
            images: HashMap::new(),
            frame: 0,
        }
    }

    fn buffer(gpu: &Gpu, count: usize) -> wgpu::Buffer {
        gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("фигуры"),
            size: (count * size_of::<Instance>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn group(
        gpu: &Gpu,
        viewport: &wgpu::Buffer,
        instances: &wgpu::Buffer,
        ramps: &wgpu::Texture,
    ) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("кадр"),
            layout: &gpu.frame_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: viewport.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: instances.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(
                        &ramps.create_view(&Default::default()),
                    ),
                },
            ],
        })
    }

    fn draw(&mut self, encoder: &mut Encoder, clear: [f32; 4], target: &wgpu::Texture) {
        self.frame += 1;
        let gpu = self.gpu.clone();
        let size = target.size();
        let viewport = [size.width as f32, size.height as f32, 0.0, 0.0];
        gpu.queue.write_buffer(&self.viewport, 0, bytemuck::bytes_of(&viewport));

        let bytes: &[u8] = bytemuck::cast_slice(&encoder.instances);
        if bytes.len() as u64 > self.instances.size() {
            self.instances = Self::buffer(&gpu, encoder.instances.len().next_power_of_two());
            self.group = Self::group(&gpu, &self.viewport, &self.instances, &self.ramps);
        }
        if !bytes.is_empty() {
            gpu.queue.write_buffer(&self.instances, 0, bytes);
        }
        if !encoder.ramps.is_empty() {
            let rows = (encoder.ramps.len() / RAMP) as u32;
            let data = bytemuck::cast_slice(&encoder.ramps);
            gpu.upload(&self.ramps, 0, RAMP as u32, rows, data);
        }

        let atlas = &mut encoder.atlas;
        if self.atlas.as_ref().is_none_or(|a| a.0 != atlas.version) {
            let texture = gpu.texture(atlas.size, atlas.size);
            let group = gpu.texture_group(&texture);
            self.atlas = Some((atlas.version, texture, group));
            atlas.dirty = Some(0..atlas.size);
        }
        let (_, atlas_texture, atlas_group) = self.atlas.as_ref().expect("атлас создан выше");
        if let Some(rows) = atlas.dirty.take() {
            let row = (atlas.size * 4) as usize;
            let data = &atlas.data[rows.start as usize * row..rows.end as usize * row];
            gpu.upload(atlas_texture, rows.start, atlas.size, rows.end - rows.start, data);
        }
        for batch in &encoder.batches {
            if let Texture::Image(image, n) = &batch.texture {
                let frame = self.frame;
                self.images
                    .entry((image.id, *n))
                    .or_insert_with(|| {
                        let level = image.level(*n);
                        let texture = gpu.texture(level.width, level.height);
                        gpu.upload(&texture, 0, level.width, level.height, &level.data);
                        (gpu.texture_group(&texture), frame)
                    })
                    .1 = frame;
            }
        }
        // Давно не показанные картинки память не занимают.
        let frame = self.frame;
        self.images.retain(|_, (_, used)| frame - *used < 120);

        let mut commands = gpu.device.create_command_encoder(&Default::default());
        {
            let view = target.create_view(&Default::default());
            let mut pass = commands.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rustxaml"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear[0] as f64,
                            g: clear[1] as f64,
                            b: clear[2] as f64,
                            a: clear[3] as f64,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&gpu.pipeline(target.format()));
            pass.set_bind_group(0, &self.group, &[]);
            for batch in &encoder.batches {
                let group = match &batch.texture {
                    Texture::Atlas => atlas_group,
                    Texture::Image(image, n) => &self.images[&(image.id, *n)].0,
                };
                pass.set_bind_group(1, group, &[]);
                pass.draw(0..4, batch.range.clone());
            }
        }
        gpu.queue.submit([commands.finish()]);
    }
}

/// Окно, в которое рисует видеокарта.
pub(crate) struct Surface {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    frames: Frames,
    stale: Cell<bool>,
}

impl Surface {
    pub fn new(window: Arc<Window>, transparent: bool) -> Result<Self, CanvasError> {
        let ready = shared()
            .filter(|g| !g.lost.load(Ordering::Relaxed) && (g.transparent || !transparent));
        let (gpu, surface) = match ready {
            Some(gpu) => {
                let surface = gpu.instance.create_surface(window.clone()).map_err(error)?;
                (gpu, surface)
            }
            None => {
                let mut result = Err(CanvasError("видеокарта не найдена".into()));
                for backends in backends() {
                    let instance = instance(backends, transparent);
                    result = instance
                        .create_surface(window.clone())
                        .map_err(error)
                        .and_then(|s| Ok((Rc::new(Gpu::new(instance, Some(&s), transparent)?), s)));
                    if result.is_ok() {
                        break;
                    }
                }
                let (gpu, surface) = result?;
                share(&gpu);
                (gpu, surface)
            }
        };
        let size = window.inner_size();
        let capabilities = surface.get_capabilities(&gpu.adapter);
        // Цвета смешиваются как в браузерах и WPF, поэтому нужен формат без пересчёта яркости.
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|f| {
                matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm)
            })
            .or_else(|| capabilities.formats.first().copied())
            .ok_or_else(|| CanvasError("видеокарта не умеет рисовать в это окно".into()))?;
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| CanvasError("видеокарта не умеет рисовать в это окно".into()))?;
        config.format = format;
        config.desired_maximum_frame_latency = 1;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        if transparent
            && capabilities.alpha_modes.contains(&wgpu::CompositeAlphaMode::PreMultiplied)
        {
            config.alpha_mode = wgpu::CompositeAlphaMode::PreMultiplied;
        }
        surface.configure(&gpu.device, &config);
        Ok(Self { window, surface, config, frames: Frames::new(gpu), stale: Cell::new(false) })
    }

    pub fn is_transparent(&self) -> bool {
        self.config.alpha_mode == wgpu::CompositeAlphaMode::PreMultiplied
    }

    /// `false` — видеокарта потеряна и окно надо создать заново.
    pub fn draw(&mut self, encoder: &mut Encoder, clear: [f32; 4]) -> bool {
        let gpu = self.frames.gpu.clone();
        if gpu.lost.load(Ordering::Relaxed) {
            return false;
        }
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return true;
        }
        if (size.width, size.height) != (self.config.width, self.config.height)
            || self.stale.replace(false)
        {
            (self.config.width, self.config.height) = (size.width, size.height);
            self.surface.configure(&gpu.device, &self.config);
        }
        let mut target = self.surface.get_current_texture();
        if matches!(target, wgpu::CurrentSurfaceTexture::Outdated) {
            self.surface.configure(&gpu.device, &self.config);
            target = self.surface.get_current_texture();
        }
        match target {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                self.frames.draw(encoder, clear, &frame.texture);
                self.window.pre_present_notify();
                gpu.queue.present(frame);
                true
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Outdated => {
                self.stale.set(true);
                self.window.request_redraw();
                true
            }
            wgpu::CurrentSurfaceTexture::Occluded => true,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Validation => false,
        }
    }
}

/// Кадр в память — для проверок и снимков.
pub(crate) fn offscreen(
    encoder: &mut Encoder,
    clear: [f32; 4],
    width: u32,
    height: u32,
) -> Result<Bitmap, CanvasError> {
    let gpu = match shared() {
        Some(gpu) => gpu,
        None => {
            let mut result = Err(CanvasError("видеокарта не найдена".into()));
            for backends in backends() {
                result = Gpu::new(instance(backends, false), None, false);
                if result.is_ok() {
                    break;
                }
            }
            let gpu = Rc::new(result?);
            share(&gpu);
            gpu
        }
    };
    let extent = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("снимок"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    Frames::new(gpu.clone()).draw(encoder, clear, &target);

    let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("снимок"),
        size: (row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut commands = gpu.device.create_command_encoder(&Default::default());
    commands.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(height),
            },
        },
        extent,
    );
    gpu.queue.submit([commands.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).map_err(error)?;
    let mapped = buffer.slice(..).get_mapped_range().map_err(error)?;
    let data = mapped
        .chunks(row as usize)
        .flat_map(|line| line[..(width * 4) as usize].iter().copied())
        .collect();
    Ok(Bitmap { width, height, data })
}

/// Имя видеокарты и способа доступа к ней.
pub(crate) fn describe() -> Option<String> {
    shared().map(|g| {
        let info = g.adapter.get_info();
        format!("{} ({:?})", info.name, info.backend)
    })
}
