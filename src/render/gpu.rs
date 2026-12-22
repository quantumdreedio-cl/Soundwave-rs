//! wgpu setup for the ring: DX12 backend, transparent swap chain, one uniform
//! buffer with the 32 band levels and the settings, and one shader.

use std::sync::Arc;

use anyhow::{Context, Result};
use winit::window::Window;

use crate::analyze::BANDS;

/// Bytes of the band levels: 32 floats, rewritten each frame.
const LEVELS_BYTES: u64 = (BANDS * size_of::<f32>()) as u64;
/// Bytes of the settings after the levels: bar count, opacity, colour (two vec4s).
const SETTINGS_BYTES: u64 = 32;
/// Bytes of the uniform buffer.
const LEVELS_SIZE: u64 = LEVELS_BYTES + SETTINGS_BYTES;

/// Everything the render path needs. `render` does not allocate.
pub struct Gpu {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    levels: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

impl Gpu {
    /// Create the surface on DX12 and build the ring pipeline for `window`.
    ///
    /// `bars`, `opacity` and `colour` (linear RGB) are written to the uniform
    /// buffer once; the render path only uploads the band levels.
    pub fn new(window: Arc<Window>, bars: u32, opacity: f32, colour: [f32; 3]) -> Result<Self> {
        let size = window.inner_size();

        // `DxgiFromVisual` presents through a DirectComposition visual, which
        // supports per-pixel alpha. The default HWND swap chain is always opaque.
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::DX12;
        desc.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
        let instance = wgpu::Instance::new(desc);

        let surface = instance
            .create_surface(Arc::clone(&window))
            .context("failed to create the wgpu surface")?;

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: false,
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .context("no DX12 adapter can draw on the ring window")?;

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("soundwave"),
            ..Default::default()
        }))
        .context("failed to open the graphics device")?;

        let info = adapter.get_info();
        log::info!("ring drawn by {} ({:?})", info.name, info.backend);

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|format| {
                matches!(
                    format,
                    wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Rgba8UnormSrgb
                )
            })
            .or_else(|| caps.formats.first().copied())
            .context("the surface reports no texture format")?;
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::Fifo
        };
        let alpha_mode = if caps
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
        {
            wgpu::CompositeAlphaMode::PreMultiplied
        } else {
            log::warn!(
                "surface has no transparent alpha mode; the ring may have a solid background"
            );
            wgpu::CompositeAlphaMode::Opaque
        };

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
        };
        surface.configure(&device, &config);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ring"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ring.wgsl").into()),
        });

        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("levels"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ring"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });

        let levels = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("levels"),
            size: LEVELS_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("levels"),
            layout: &bind_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: levels.as_entire_binding(),
            }],
        });

        // Settings for the shader: params (bars, opacity, 0, 0) and colour (r, g, b, 0).
        let mut settings = [0.0f32; 8];
        settings[0] = bars as f32;
        settings[1] = opacity;
        settings[4..7].copy_from_slice(&colour);
        queue.write_buffer(&levels, LEVELS_BYTES, bytemuck::cast_slice(&settings));

        // The shader writes premultiplied colour, so no blend state is needed.
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ring"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        Ok(Self {
            surface,
            device,
            queue,
            config,
            pipeline,
            levels,
            bind_group,
        })
    }

    /// Match the swap chain to a new window size. Zero sizes are ignored.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    /// Draw one frame: clear to transparent, then draw the ring on top.
    ///
    /// Uploads 128 bytes of levels and nothing else. A lost or outdated
    /// surface is reconfigured and the frame is skipped.
    pub fn render(&mut self, bands: &[f32; BANDS]) {
        self.queue
            .write_buffer(&self.levels, 0, bytemuck::cast_slice(bands));
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                self.surface.configure(&self.device, &self.config);
                frame
            }
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            // Timeout, Occluded and Validation: skip this frame.
            _ => return,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("ring"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ring"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(Some(encoder.finish()));
        self.queue.present(frame);
    }
}
