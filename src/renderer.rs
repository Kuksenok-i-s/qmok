use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::Arc;

use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use egui_wgpu::{Renderer as EguiRenderer, ScreenDescriptor};
use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::effects::EffectKind;
use crate::settings::PlayerSettings;
use crate::visual::{self, VisualFrame};

const POST_SHADER: &str = include_str!("effects/post_process.wgsl");
const UNIFORM_SIZE: NonZeroU64 = NonZeroU64::new(32).expect("uniform size");

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct EffectUniforms {
    time: f32,
    width: f32,
    height: f32,
    intensity: f32,
    speed: f32,
    audio_level: f32,
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PostUniforms {
    blur: f32,
    glow: f32,
    texel_x: f32,
    texel_y: f32,
    audio_level: f32,
    _pad: [f32; 3],
}

struct SceneTarget {
    #[allow(dead_code)]
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    post_pipeline: wgpu::RenderPipeline,
    effect_bind_group: wgpu::BindGroup,
    post_bind_group: wgpu::BindGroup,
    effect_uniform_buffer: wgpu::Buffer,
    post_uniform_buffer: wgpu::Buffer,
    sampler: wgpu::Sampler,
    scene: SceneTarget,
    egui_renderer: EguiRenderer,
    effect_bind_group_layout: wgpu::BindGroupLayout,
    effect_pipelines: HashMap<EffectKind, wgpu::RenderPipeline>,
    current_effect: EffectKind,
}

impl Renderer {
    /// Инициализирует wgpu, scene texture, effect/post pipelines и egui renderer.
    pub async fn new(window: Arc<Window>, settings: &PlayerSettings) -> Result<Self> {
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });

        let surface = instance.create_surface(window.clone())?;

        let adapter = Self::request_adapter(&instance, &surface).await?;

        let info = adapter.get_info();
        let downlevel = adapter.get_downlevel_capabilities();
        eprintln!(
            "qmok: GPU adapter '{}' ({:?}, {:?}); shader model {:?}",
            info.name, info.backend, info.device_type, downlevel.shader_model
        );

        // Самый консервативный профиль лимитов: WebGL2 / GLES3.0 — уровень очень
        // старых встроек Intel (HD 3000/4000) и старых Nvidia/AMD. Наши шейдеры —
        // только fullscreen-fragment с uniform + textureSample, без storage-буферов
        // и compute, поэтому этого профиля достаточно. `using_resolution` поднимает
        // лимиты размеров текстур до реальных у адаптера (для больших/HiDPI окон).
        let required_limits =
            wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("qmok-device"),
                    required_features: wgpu::Features::empty(),
                    required_limits,
                    memory_hints: Default::default(),
                },
                None,
            )
            .await
            .context("Failed to create wgpu device")?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let effect_bind_group_layout = Self::effect_bind_group_layout(&device);
        let post_bind_group_layout = Self::post_bind_group_layout(&device);

        let effect_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("effect-uniform-buffer"),
            contents: bytemuck::bytes_of(&Self::effect_uniforms(
                settings,
                width,
                height,
                0.0,
                0.0,
                crate::track_meta::DEFAULT_BPM,
            )),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let post_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("post-uniform-buffer"),
            contents: bytemuck::bytes_of(&Self::post_uniforms(settings, width, height, 0.0)),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let effect_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("effect-bind-group"),
            layout: &effect_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: effect_uniform_buffer.as_entire_binding(),
            }],
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("scene-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let scene = Self::create_scene_target(&device, width, height, format);
        let post_bind_group = Self::create_post_bind_group(
            &device,
            &post_bind_group_layout,
            &sampler,
            &scene.view,
            &post_uniform_buffer,
        );

        let mut effect_pipelines = HashMap::new();
        for effect in EffectKind::ALL {
            let pipeline =
                Self::create_effect_pipeline(&device, format, &effect_bind_group_layout, effect)?;
            effect_pipelines.insert(effect, pipeline);
        }
        let post_pipeline = Self::create_post_pipeline(&device, format, &post_bind_group_layout)?;
        let egui_renderer = EguiRenderer::new(&device, format, None, 1, false);

        Ok(Self {
            surface,
            device,
            queue,
            config,
            post_pipeline,
            effect_bind_group,
            post_bind_group,
            effect_uniform_buffer,
            post_uniform_buffer,
            sampler,
            scene,
            egui_renderer,
            effect_bind_group_layout,
            effect_pipelines,
            current_effect: settings.effect,
        })
    }

    /// Подбирает совместимый GPU-адаптер, перебирая варианты по убыванию
    /// требований: производительный → энергоэффективный → любой → софт-фолбэк.
    /// На некоторых машинах (интегрированный GPU, VM, удалённый рабочий стол)
    /// `HighPerformance` без фолбэка не находит адаптер, поэтому нужен перебор.
    async fn request_adapter(
        instance: &wgpu::Instance,
        surface: &wgpu::Surface<'static>,
    ) -> Result<wgpu::Adapter> {
        let candidates = [
            (wgpu::PowerPreference::HighPerformance, false),
            (wgpu::PowerPreference::LowPower, false),
            (wgpu::PowerPreference::None, false),
            (wgpu::PowerPreference::None, true),
        ];

        for (power_preference, force_fallback_adapter) in candidates {
            if let Some(adapter) = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference,
                    compatible_surface: Some(surface),
                    force_fallback_adapter,
                })
                .await
            {
                return Ok(adapter);
            }
        }

        // Последняя попытка: явно перебрать все адаптеры всех бэкендов и взять
        // первый, который умеет рисовать в наш surface.
        if let Some(adapter) = instance
            .enumerate_adapters(wgpu::Backends::all())
            .into_iter()
            .find(|adapter| adapter.is_surface_supported(surface))
        {
            return Ok(adapter);
        }

        Err(anyhow::anyhow!("No compatible GPU adapter found"))
    }

    /// Переконфигурирует surface и scene texture под новый размер окна.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }

        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);

        self.scene = Self::create_scene_target(&self.device, width, height, self.config.format);
        let post_bind_group_layout = Self::post_bind_group_layout(&self.device);
        self.post_bind_group = Self::create_post_bind_group(
            &self.device,
            &post_bind_group_layout,
            &self.sampler,
            &self.scene.view,
            &self.post_uniform_buffer,
        );
    }

    /// Переключает effect pipeline из кэша при смене пресета.
    pub fn sync_settings(&mut self, settings: &PlayerSettings) -> Result<()> {
        if settings.effect == self.current_effect {
            return Ok(());
        }

        if self.effect_pipelines.contains_key(&settings.effect) {
            self.current_effect = settings.effect;
            return Ok(());
        }

        let pipeline = Self::create_effect_pipeline(
            &self.device,
            self.config.format,
            &self.effect_bind_group_layout,
            settings.effect,
        )?;
        self.effect_pipelines.insert(settings.effect, pipeline);
        self.current_effect = settings.effect;
        Ok(())
    }

    fn effect_pipeline(&self) -> &wgpu::RenderPipeline {
        self.effect_pipelines
            .get(&self.current_effect)
            .expect("missing effect pipeline")
    }

    /// Рисует effect → post-process → egui и показывает кадр на экране.
    pub fn render(
        &mut self,
        window: &Window,
        settings: &PlayerSettings,
        frame: VisualFrame,
        egui_full_output: &egui::FullOutput,
        egui_primitives: &[egui::ClippedPrimitive],
    ) -> Result<()> {
        self.sync_settings(settings)?;

        let output = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost) => {
                self.surface.configure(&self.device, &self.config);
                return Ok(());
            }
            Err(wgpu::SurfaceError::Outdated) | Err(wgpu::SurfaceError::Timeout) => return Ok(()),
            Err(err) => return Err(err.into()),
        };

        let surface_view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        self.queue.write_buffer(
            &self.effect_uniform_buffer,
            0,
            bytemuck::bytes_of(&Self::effect_uniforms(
                settings,
                self.config.width,
                self.config.height,
                frame.time,
                frame.audio_level,
                frame.bpm,
            )),
        );
        self.queue.write_buffer(
            &self.post_uniform_buffer,
            0,
            bytemuck::bytes_of(&Self::post_uniforms(
                settings,
                self.config.width,
                self.config.height,
                frame.audio_level,
            )),
        );

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("render-encoder"),
            });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.scene.view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(self.effect_pipeline());
            pass.set_bind_group(0, &self.effect_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("post-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &surface_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.05,
                            g: 0.05,
                            b: 0.08,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.post_pipeline);
            pass.set_bind_group(0, &self.post_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }

        let screen_descriptor = ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: window.scale_factor() as f32,
        };

        let clipped_primitives = egui_primitives;

        for (id, delta) in &egui_full_output.textures_delta.set {
            self.egui_renderer
                .update_texture(&self.device, &self.queue, *id, delta);
        }
        for id in &egui_full_output.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }

        self.egui_renderer.update_buffers(
            &self.device,
            &self.queue,
            &mut encoder,
            clipped_primitives,
            &screen_descriptor,
        );

        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &surface_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            let mut pass = pass.forget_lifetime();
            self.egui_renderer
                .render(&mut pass, clipped_primitives, &screen_descriptor);
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        Ok(())
    }

    fn effect_uniforms(
        settings: &PlayerSettings,
        width: u32,
        height: u32,
        elapsed: f32,
        audio_level: f32,
        bpm: f32,
    ) -> EffectUniforms {
        EffectUniforms {
            time: elapsed,
            width: width as f32,
            height: height as f32,
            intensity: settings.intensity,
            speed: visual::capped_effect_speed(settings, settings.effect, bpm),
            audio_level,
            _pad: [0.0; 2],
        }
    }

    fn post_uniforms(
        settings: &PlayerSettings,
        width: u32,
        height: u32,
        audio_level: f32,
    ) -> PostUniforms {
        PostUniforms {
            blur: settings.blur,
            glow: settings.glow,
            texel_x: 1.0 / width.max(1) as f32,
            texel_y: 1.0 / height.max(1) as f32,
            audio_level,
            _pad: [0.0; 3],
        }
    }

    fn effect_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("effect-bind-group-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: Some(UNIFORM_SIZE),
                },
                count: None,
            }],
        })
    }

    fn post_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post-bind-group-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: Some(UNIFORM_SIZE),
                    },
                    count: None,
                },
            ],
        })
    }

    fn create_scene_target(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> SceneTarget {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene-texture"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        SceneTarget { texture, view }
    }

    fn create_post_bind_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        scene_view: &wgpu::TextureView,
        post_uniform_buffer: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post-bind-group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(scene_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: post_uniform_buffer.as_entire_binding(),
                },
            ],
        })
    }

    fn create_effect_pipeline(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        bind_group_layout: &wgpu::BindGroupLayout,
        effect: EffectKind,
    ) -> Result<wgpu::RenderPipeline> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("effect-shader"),
            source: wgpu::ShaderSource::Wgsl(effect.shader_source().into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("effect-pipeline-layout"),
            bind_group_layouts: &[bind_group_layout],
            push_constant_ranges: &[],
        });

        Ok(
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("effect-pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            }),
        )
    }

    fn create_post_pipeline(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        bind_group_layout: &wgpu::BindGroupLayout,
    ) -> Result<wgpu::RenderPipeline> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post-shader"),
            source: wgpu::ShaderSource::Wgsl(POST_SHADER.into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post-pipeline-layout"),
            bind_group_layouts: &[bind_group_layout],
            push_constant_ranges: &[],
        });

        Ok(
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("post-pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            }),
        )
    }
}
