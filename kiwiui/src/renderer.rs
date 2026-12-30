use std::sync::{Arc, Mutex, OnceLock};

use winit::window::Window;

use crate::PixelBuffer;

static HEADLESS_PRIMARY_INSTANCE: OnceLock<wgpu::Instance> = OnceLock::new();
static HEADLESS_FALLBACK_INSTANCE: OnceLock<wgpu::Instance> = OnceLock::new();
static HEADLESS_INIT_LOCK: Mutex<()> = Mutex::new(());

const BLIT_SHADER: &str = r#"
struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var out: VsOut;
    let x = f32((idx << 1u) & 2u);
    let y = f32(idx & 2u);
    out.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

@group(0) @binding(0) var fb_tex: texture_2d<f32>;
@group(0) @binding(1) var fb_sampler: sampler;

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(fb_tex, fb_sampler, in.uv);
}
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentOutcome {
    Presented,
    SurfaceLostOrOutdated,
    Error,
}

pub struct WgpuBlitCore {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    tex_w: u32,
    tex_h: u32,
    target_format: wgpu::TextureFormat,
}

impl WgpuBlitCore {
    fn from_device(
        device: wgpu::Device,
        queue: wgpu::Queue,
        target_format: wgpu::TextureFormat,
        fb_w: u32,
        fb_h: u32,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kiwiui-blit-shader"),
            source: wgpu::ShaderSource::Wgsl(BLIT_SHADER.into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("kiwiui-fb-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("kiwiui-blit-layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("kiwiui-blit-pipeline"),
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
                    format: target_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("kiwiui-nearest-sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let tw = fb_w.max(1);
        let th = fb_h.max(1);
        let fb_format = fb_texture_format_for(target_format);
        let (texture, bind_group) =
            create_fb_texture(&device, &bind_group_layout, &sampler, tw, th, fb_format);

        Self {
            device,
            queue,
            pipeline,
            bind_group_layout,
            sampler,
            texture,
            bind_group,
            tex_w: tw,
            tex_h: th,
            target_format,
        }
    }

    pub fn new_headless(fb_w: u32, fb_h: u32) -> Result<Self, String> {
        let _init_guard = HEADLESS_INIT_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .map_err(|e| format!("Failed to init async runtime for GPU: {}", e))?;

        let request_adapter_for = |instance: &wgpu::Instance| {
            rt.block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: false,
            }))
            .or_else(|| {
                rt.block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: None,
                    force_fallback_adapter: true,
                }))
            })
        };

        let primary_instance = HEADLESS_PRIMARY_INSTANCE.get_or_init(|| {
            let backends = wgpu::Backends::from_env().unwrap_or(wgpu::Backends::PRIMARY);
            wgpu::Instance::new(&wgpu::InstanceDescriptor {
                backends,
                ..Default::default()
            })
        });

        let adapter = request_adapter_for(primary_instance)
            .or_else(|| {
                let fallback_instance = HEADLESS_FALLBACK_INSTANCE.get_or_init(|| {
                    wgpu::Instance::new(&wgpu::InstanceDescriptor {
                        backends: wgpu::Backends::all(),
                        ..Default::default()
                    })
                });
                request_adapter_for(fallback_instance)
            })
            .ok_or_else(|| "No suitable GPU/software adapter found".to_string())?;

        let (device, queue) = rt
            .block_on(
                adapter.request_device(
                    &wgpu::DeviceDescriptor {
                        label: Some("kiwiui-headless-device"),
                        required_features: wgpu::Features::empty(),
                        required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                            .using_resolution(adapter.limits()),
                        memory_hints: wgpu::MemoryHints::MemoryUsage,
                    },
                    None,
                ),
            )
            .map_err(|e| format!("Failed to request GPU device: {}", e))?;

        Ok(Self::from_device(
            device,
            queue,
            wgpu::TextureFormat::Rgba8Unorm,
            fb_w,
            fb_h,
        ))
    }

    fn upload_fb(&mut self, fb: &PixelBuffer) -> Result<(), String> {
        validate_fb(fb)?;

        if fb.width != self.tex_w || fb.height != self.tex_h {
            let fb_format = fb_texture_format_for(self.target_format);
            let (tex, bg) = create_fb_texture(
                &self.device,
                &self.bind_group_layout,
                &self.sampler,
                fb.width,
                fb.height,
                fb_format,
            );
            self.texture = tex;
            self.bind_group = bg;
            self.tex_w = fb.width;
            self.tex_h = fb.height;
        }

        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &fb.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(fb.width * 4),
                rows_per_image: Some(fb.height),
            },
            wgpu::Extent3d {
                width: fb.width,
                height: fb.height,
                depth_or_array_layers: 1,
            },
        );

        Ok(())
    }

    fn encode_blit_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("kiwiui-blit-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }

    pub fn upload_and_draw(&mut self, fb: &PixelBuffer, target_view: &wgpu::TextureView) {
        if self.upload_fb(fb).is_err() {
            return;
        }

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("kiwiui-blit-encoder"),
            });
        self.encode_blit_pass(&mut encoder, target_view);
        self.queue.submit(std::iter::once(encoder.finish()));
    }

    pub fn render_to_rgba(&mut self, fb: &PixelBuffer) -> Result<Vec<u8>, String> {
        if self.target_format != wgpu::TextureFormat::Rgba8Unorm {
            return Err(format!(
                "render_to_rgba requires Rgba8Unorm target_format, got {:?}",
                self.target_format
            ));
        }

        self.upload_fb(fb)?;

        let offscreen = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kiwiui-offscreen-target"),
            size: wgpu::Extent3d {
                width: fb.width,
                height: fb.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = offscreen.create_view(&wgpu::TextureViewDescriptor::default());

        let unpadded_bytes_per_row = fb.width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
        let buffer_size = (padded_bytes_per_row as u64) * (fb.height as u64);

        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kiwiui-readback-staging"),
            size: buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("kiwiui-headless-blit-encoder"),
            });
        self.encode_blit_pass(&mut encoder, &target_view);
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &offscreen,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(fb.height),
                },
            },
            wgpu::Extent3d {
                width: fb.width,
                height: fb.height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(std::iter::once(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| format!("GPU readback channel closed: {}", e))?
            .map_err(|e| format!("Failed to map GPU readback buffer: {:?}", e))?;

        let mapped = slice.get_mapped_range();
        let mut out = Vec::with_capacity((unpadded_bytes_per_row * fb.height) as usize);
        let row_bytes = unpadded_bytes_per_row as usize;
        let padded_row_bytes = padded_bytes_per_row as usize;
        for row in 0..fb.height as usize {
            let start = row * padded_row_bytes;
            out.extend_from_slice(&mapped[start..start + row_bytes]);
        }
        drop(mapped);
        staging.unmap();

        Ok(out)
    }
}

impl Drop for WgpuBlitCore {
    fn drop(&mut self) {
        self.device.poll(wgpu::Maintain::Wait);
    }
}

pub struct WgpuBlitter {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    core: WgpuBlitCore,
}

impl WgpuBlitter {
    pub fn new(window: Arc<Window>, fb_w: u32, fb_h: u32) -> Result<Self, String> {
        let size = window.inner_size();
        let surf_w = size.width.max(1);
        let surf_h = size.height.max(1);

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });
        let surface = instance
            .create_surface(window)
            .map_err(|e| format!("Failed to create wgpu surface: {}", e))?;

        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .map_err(|e| format!("Failed to init async runtime for GPU: {}", e))?;

        let adapter = rt
            .block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            }))
            .or_else(|| {
                rt.block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: true,
                }))
            })
            .ok_or_else(|| "No suitable GPU/software adapter found".to_string())?;

        let (device, queue) = rt
            .block_on(
                adapter.request_device(
                    &wgpu::DeviceDescriptor {
                        label: Some("kiwiui-device"),
                        required_features: wgpu::Features::empty(),
                        required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                            .using_resolution(adapter.limits()),
                        memory_hints: wgpu::MemoryHints::MemoryUsage,
                    },
                    None,
                ),
            )
            .map_err(|e| format!("Failed to request GPU device: {}", e))?;

        let caps = surface.get_capabilities(&adapter);
        let first_format = caps
            .formats
            .first()
            .copied()
            .ok_or_else(|| "Surface reported no supported texture formats".to_string())?;
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(first_format);
        let alpha_mode = caps
            .alpha_modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Auto);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: surf_w,
            height: surf_h,
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let core = WgpuBlitCore::from_device(device, queue, format, fb_w, fb_h);

        Ok(Self {
            surface,
            config,
            core,
        })
    }

    pub fn resize_surface(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.core.device, &self.config);
    }

    pub fn present(&mut self, fb: &PixelBuffer) -> PresentOutcome {
        if validate_fb(fb).is_err() {
            return PresentOutcome::Error;
        }

        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.core.device, &self.config);
                return PresentOutcome::SurfaceLostOrOutdated;
            }
            Err(_) => return PresentOutcome::Error,
        };

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.core.upload_and_draw(fb, &view);
        frame.present();
        PresentOutcome::Presented
    }
}

fn validate_fb(fb: &PixelBuffer) -> Result<(), String> {
    if fb.width == 0 || fb.height == 0 {
        return Err(format!(
            "PixelBuffer must have non-zero dimensions, got {}x{}",
            fb.width, fb.height
        ));
    }
    let expected = (fb.width as usize)
        .checked_mul(fb.height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "PixelBuffer dimensions overflow byte size".to_string())?;
    if fb.pixels.len() != expected {
        return Err(format!(
            "PixelBuffer length mismatch: expected {} bytes for {}x{}, got {}",
            expected,
            fb.width,
            fb.height,
            fb.pixels.len()
        ));
    }
    Ok(())
}

fn fb_texture_format_for(target_format: wgpu::TextureFormat) -> wgpu::TextureFormat {
    if target_format.is_srgb() {
        wgpu::TextureFormat::Rgba8UnormSrgb
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    }
}

fn create_fb_texture(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> (wgpu::Texture, wgpu::BindGroup) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("kiwiui-fb-texture"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("kiwiui-fb-bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    (texture, bind_group)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill_pattern(fb: &mut PixelBuffer) {
        for y in 0..fb.height {
            for x in 0..fb.width {
                let idx = ((y * fb.width + x) * 4) as usize;
                fb.pixels[idx] = ((x * 37 + y * 13 + 7) % 256) as u8;
                fb.pixels[idx + 1] = ((x * 17 + y * 53 + 29) % 256) as u8;
                fb.pixels[idx + 2] = ((x * 71 + y * 97 + 113) % 256) as u8;
                fb.pixels[idx + 3] = if (x + y) % 3 == 0 { 255 } else { 180 };
            }
        }
    }

    #[test]
    fn headless_blit_roundtrip_odd_widths_and_resize() {
        let mut core =
            WgpuBlitCore::new_headless(3, 2).expect("headless WgpuBlitCore should initialize");

        // Odd 3px width -> 12 bytes/row, requires 256-byte row alignment padding on readback
        let mut fb_small = PixelBuffer::new(3, 2);
        fill_pattern(&mut fb_small);
        let out_small = core
            .render_to_rgba(&fb_small)
            .expect("render_to_rgba should succeed for 3x2");
        assert_eq!(out_small, fb_small.pixels);

        // Resize to non-64px width (71x19 -> 284 bytes/row -> padded to 512 bytes/row)
        let mut fb_odd = PixelBuffer::new(71, 19);
        fill_pattern(&mut fb_odd);
        let out_odd = core
            .render_to_rgba(&fb_odd)
            .expect("render_to_rgba should succeed after resize to 71x19");
        assert_eq!(out_odd, fb_odd.pixels);

        // Shrink back to 1x1 (4 bytes/row -> padded to 256 bytes/row)
        let mut fb_tiny = PixelBuffer::new(1, 1);
        fb_tiny.pixels.copy_from_slice(&[12, 34, 56, 255]);
        let out_tiny = core
            .render_to_rgba(&fb_tiny)
            .expect("render_to_rgba should succeed after shrinking to 1x1");
        assert_eq!(out_tiny, fb_tiny.pixels);
    }

    #[test]
    fn headless_blit_rejects_mismatched_pixel_buffer() {
        let mut core =
            WgpuBlitCore::new_headless(4, 4).expect("headless WgpuBlitCore should initialize");
        let mut bad_fb = PixelBuffer::new(4, 4);
        bad_fb.pixels.pop();
        let err = core
            .render_to_rgba(&bad_fb)
            .expect_err("mismatched pixel length should fail validation");
        assert!(err.contains("mismatch"), "unexpected error: {}", err);
    }

    #[test]
    fn fb_texture_format_matches_target_srgb_and_linear() {
        assert_eq!(
            fb_texture_format_for(wgpu::TextureFormat::Bgra8UnormSrgb),
            wgpu::TextureFormat::Rgba8UnormSrgb
        );
        assert_eq!(
            fb_texture_format_for(wgpu::TextureFormat::Rgba8UnormSrgb),
            wgpu::TextureFormat::Rgba8UnormSrgb
        );
        assert_eq!(
            fb_texture_format_for(wgpu::TextureFormat::Bgra8Unorm),
            wgpu::TextureFormat::Rgba8Unorm
        );
        assert_eq!(
            fb_texture_format_for(wgpu::TextureFormat::Rgba8Unorm),
            wgpu::TextureFormat::Rgba8Unorm
        );
    }
}
