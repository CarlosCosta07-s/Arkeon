//! Presenter WGPU para o canvas RGBA8 do Arkeon.
//!
//! A criação é assíncrona para não bloquear o callback Resumed do Android.
//! O chamador deve descartar o presenter durante Suspended e criar outro após
//! a retomada, pois a superfície nativa pode ter sido invalidada pelo sistema.

use std::borrow::Cow;
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::num::NonZeroU64;
use std::sync::Arc;

use arkeon_renderer::upload::GpuUploadFrame;
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

/// Resultado de uma tentativa de apresentação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentStatus {
    /// O canvas foi copiado para a textura e apresentado.
    Presented,
    /// O tamanho solicitado já corresponde à configuração ativa.
    Unchanged,
    /// O frame foi apresentado, mas a superfície pediu reconfiguração.
    PresentedSuboptimal,
    /// A superfície estava desatualizada e foi reconfigurada; tente no próximo frame.
    Reconfigured,
    /// A superfície foi perdida e recriada; tente no próximo frame.
    SurfaceRecreated,
    /// A janela está minimizada ou tem dimensões vazias.
    SkippedMinimized,
    /// A aquisição de frame expirou; tente no próximo ciclo.
    SkippedTimeout,
    /// A janela está ocluída; aguarde ficar visível.
    SkippedOccluded,
}

/// Erros de criação ou apresentação WGPU.
#[derive(Debug)]
pub enum WgpuPresenterError {
    /// A dimensão inicial do canvas é zero.
    InvalidCanvasExtent,
    /// WGPU não conseguiu criar a superfície nativa.
    SurfaceCreation(String),
    /// Nenhum adapter oferece suporte à superfície.
    AdapterUnavailable,
    /// A superfície não oferece uma configuração utilizável.
    UnsupportedSurface,
    /// Falha ao criar o dispositivo lógico.
    DeviceRequest(String),
    /// O buffer recebido não corresponde à dimensão do canvas.
    UploadDimensionsMismatch {
        /// Largura esperada.
        expected_width: u32,
        /// Altura esperada.
        expected_height: u32,
        /// Largura recebida.
        actual_width: u32,
        /// Altura recebida.
        actual_height: u32,
    },
    /// Os metadados do upload não cabem no buffer de staging.
    InvalidUploadLayout,
    /// WGPU reportou erro de validação ao adquirir a imagem de apresentação.
    SurfaceValidation,
}

impl Display for WgpuPresenterError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCanvasExtent => {
                formatter.write_str("dimensão inicial do canvas WGPU vazia")
            }
            Self::SurfaceCreation(error) => {
                write!(formatter, "criação da superfície WGPU: {error}")
            }
            Self::AdapterUnavailable => {
                formatter.write_str("nenhum adapter WGPU oferece suporte à janela")
            }
            Self::UnsupportedSurface => {
                formatter.write_str("a superfície não oferece uma configuração compatível")
            }
            Self::DeviceRequest(error) => {
                write!(formatter, "criação do dispositivo WGPU: {error}")
            }
            Self::UploadDimensionsMismatch {
                expected_width,
                expected_height,
                actual_width,
                actual_height,
            } => write!(
                formatter,
                "canvas esperado {expected_width}x{expected_height}; recebido {actual_width}x{actual_height}"
            ),
            Self::InvalidUploadLayout => {
                formatter.write_str("layout do buffer de upload incompatível com o staging WGPU")
            }
            Self::SurfaceValidation => {
                formatter.write_str("WGPU reportou erro de validação ao adquirir a superfície")
            }
        }
    }
}

impl Error for WgpuPresenterError {}

/// Presenter de superfície com upload RGBA8 persistente e escala sem distorção.
pub struct WgpuPresenter {
    _window: Arc<Window>,
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    canvas_width: u32,
    canvas_height: u32,
    canvas_texture: wgpu::Texture,
    staging_buffer: wgpu::Buffer,
    uniform_buffer: wgpu::Buffer,
    bind_group_layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    shader: wgpu::ShaderModule,
    pipeline: wgpu::RenderPipeline,
}

impl WgpuPresenter {
    /// Cria uma superfície WGPU e os recursos persistentes de apresentação.
    ///
    /// A janela precisa ter sido criada dentro de ApplicationHandler::resumed.
    /// A criação do adapter/dispositivo pode levar tempo; não bloqueie o callback
    /// Android de ciclo de vida. Use uma tarefa assíncrona e descarte o resultado
    /// caso a geração da superfície tenha mudado enquanto a tarefa executava.
    ///
    /// # Errors
    ///
    /// Retorna erro para dimensões vazias, falha de superfície, ausência de adapter,
    /// configuração não suportada ou falha ao criar o dispositivo.
    pub async fn new(
        window: Arc<Window>,
        display_handle: OwnedDisplayHandle,
        canvas_width: u32,
        canvas_height: u32,
    ) -> Result<Self, WgpuPresenterError> {
        if canvas_width == 0 || canvas_height == 0 {
            return Err(WgpuPresenterError::InvalidCanvasExtent);
        }

        let descriptor =
            wgpu::InstanceDescriptor::new_with_display_handle(Box::new(display_handle));
        let instance = wgpu::Instance::new(descriptor);
        let surface = instance
            .create_surface(window.clone())
            .map_err(|error| WgpuPresenterError::SurfaceCreation(error.to_string()))?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: Some(&surface),
                apply_limit_buckets: false,
            })
            .await
            .map_err(|_| WgpuPresenterError::AdapterUnavailable)?;

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Arkeon WGPU presenter device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults(),
                ..Default::default()
            })
            .await
            .map_err(|error| WgpuPresenterError::DeviceRequest(error.to_string()))?;

        let initial_size = window.inner_size();
        let width = initial_size.width.max(1);
        let height = initial_size.height.max(1);
        let mut config = surface
            .get_default_config(&adapter, width, height)
            .ok_or(WgpuPresenterError::UnsupportedSurface)?;
        config.desired_maximum_frame_latency = 1;
        surface.configure(&device, &config);

        let row_bytes = canvas_width
            .checked_mul(4)
            .ok_or(WgpuPresenterError::InvalidUploadLayout)?;
        let bytes_per_row =
            align_copy_row(row_bytes).ok_or(WgpuPresenterError::InvalidUploadLayout)?;
        let staging_size = u64::from(bytes_per_row)
            .checked_mul(u64::from(canvas_height))
            .ok_or(WgpuPresenterError::InvalidUploadLayout)?;

        let staging_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Arkeon persistent RGBA8 upload buffer"),
            size: staging_size,
            usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let canvas_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Arkeon dual-screen canvas texture"),
            size: wgpu::Extent3d {
                width: canvas_width,
                height: canvas_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
            view_formats: &[],
        });
        let canvas_view = canvas_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let bind_group_layout = create_bind_group_layout(&device);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Arkeon nearest-neighbor sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Arkeon presentation aspect-ratio uniforms"),
            size: 8,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Arkeon canvas texture bind group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&canvas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform_buffer.as_entire_binding(),
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Arkeon full-screen canvas shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(PRESENT_SHADER)),
        });
        let pipeline = create_pipeline(&device, &bind_group_layout, &shader, config.format);

        let mut presenter = Self {
            _window: window,
            instance,
            surface,
            adapter,
            device,
            queue,
            config,
            canvas_width,
            canvas_height,
            canvas_texture,
            staging_buffer,
            uniform_buffer,
            bind_group_layout,
            bind_group,
            shader,
            pipeline,
        };
        presenter.update_aspect_uniforms();
        Ok(presenter)
    }

    /// Adapter físico selecionado para a superfície.
    #[must_use]
    pub fn adapter_info(&self) -> wgpu::AdapterInfo {
        self.adapter.get_info()
    }

    /// Dimensão física configurada na superfície.
    #[must_use]
    pub const fn surface_extent(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Atualiza a dimensão da superfície sem distorcer o canvas.
    ///
    /// Dimensões zero representam minimização e não são enviadas a
    /// Surface::configure, que exige dimensões não nulas.
    pub fn resize(&mut self, width: u32, height: u32) -> PresentStatus {
        if width == 0 || height == 0 {
            return PresentStatus::SkippedMinimized;
        }
        if self.config.width == width && self.config.height == height {
            return PresentStatus::Unchanged;
        }

        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.update_aspect_uniforms();
        PresentStatus::Reconfigured
    }

    /// Limpa a superfície para preto sem desenhar uma imagem de jogo.
    ///
    /// Útil para o diagnóstico do backend antes de existir um frame real de
    /// Pokémon Platinum. Não cria pixels fictícios nem altera o canvas DS.
    ///
    /// # Errors
    ///
    /// Retorna erro quando WGPU reporta falha de validação.
    pub fn clear_black(&mut self) -> Result<PresentStatus, WgpuPresenterError> {
        self.draw_surface(None)
    }

    /// Copia o canvas RGBA8 do renderer para a textura e apresenta-o na janela.
    ///
    /// O staging buffer e a textura são persistentes. O upload exige as mesmas
    /// dimensões usadas na criação do presenter; mudanças no layout lógico
    /// precisam criar novamente seus recursos de textura.
    ///
    /// # Errors
    ///
    /// Retorna erro para dimensões/pitch incompatíveis ou falha de superfície.
    pub fn present(
        &mut self,
        upload: &GpuUploadFrame,
    ) -> Result<PresentStatus, WgpuPresenterError> {
        if upload.width() != self.canvas_width || upload.height() != self.canvas_height {
            return Err(WgpuPresenterError::UploadDimensionsMismatch {
                expected_width: self.canvas_width,
                expected_height: self.canvas_height,
                actual_width: upload.width(),
                actual_height: upload.height(),
            });
        }

        let expected_size = u64::from(upload.bytes_per_row())
            .checked_mul(u64::from(upload.rows_per_image()))
            .ok_or(WgpuPresenterError::InvalidUploadLayout)?;
        if !upload.bytes_per_row().is_multiple_of(256)
            || upload.rows_per_image() != self.canvas_height
            || u64::try_from(upload.bytes().len()).ok() != Some(expected_size)
        {
            return Err(WgpuPresenterError::InvalidUploadLayout);
        }

        self.queue
            .write_buffer(&self.staging_buffer, 0, upload.bytes());
        self.draw_surface(Some(upload))
    }

    fn draw_surface(
        &mut self,
        upload: Option<&GpuUploadFrame>,
    ) -> Result<PresentStatus, WgpuPresenterError> {
        let (frame, suboptimal) = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => (frame, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => (frame, true),
            wgpu::CurrentSurfaceTexture::Timeout => return Ok(PresentStatus::SkippedTimeout),
            wgpu::CurrentSurfaceTexture::Occluded => return Ok(PresentStatus::SkippedOccluded),
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                return Ok(PresentStatus::Reconfigured);
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                self.recreate_surface()?;
                return Ok(PresentStatus::SurfaceRecreated);
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(WgpuPresenterError::SurfaceValidation);
            }
        };

        let output_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Arkeon surface presentation encoder"),
            });

        if let Some(upload) = upload {
            encoder.copy_buffer_to_texture(
                wgpu::TexelCopyBufferInfo {
                    buffer: &self.staging_buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(upload.bytes_per_row()),
                        rows_per_image: Some(upload.rows_per_image()),
                    },
                },
                wgpu::TexelCopyTextureInfo {
                    texture: &self.canvas_texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::Extent3d {
                    width: self.canvas_width,
                    height: self.canvas_height,
                    depth_or_array_layers: 1,
                },
            );
        }

        {
            let color_attachments = [Some(wgpu::RenderPassColorAttachment {
                view: &output_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })];
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Arkeon canvas surface pass"),
                color_attachments: &color_attachments,
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if upload.is_some() {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.draw(0..3, 0..1);
            }
        }

        self.queue.submit(Some(encoder.finish()));
        self.queue.present(frame);

        if suboptimal {
            self.surface.configure(&self.device, &self.config);
            Ok(PresentStatus::PresentedSuboptimal)
        } else {
            Ok(PresentStatus::Presented)
        }
    }

    fn recreate_surface(&mut self) -> Result<(), WgpuPresenterError> {
        let surface = self
            .instance
            .create_surface(self._window.clone())
            .map_err(|error| WgpuPresenterError::SurfaceCreation(error.to_string()))?;
        let mut config = surface
            .get_default_config(&self.adapter, self.config.width, self.config.height)
            .ok_or(WgpuPresenterError::UnsupportedSurface)?;
        config.desired_maximum_frame_latency = 1;

        if config.format != self.config.format {
            self.pipeline = create_pipeline(
                &self.device,
                &self.bind_group_layout,
                &self.shader,
                config.format,
            );
        }

        self.surface = surface;
        self.config = config;
        self.surface.configure(&self.device, &self.config);
        self.update_aspect_uniforms();
        Ok(())
    }

    fn update_aspect_uniforms(&mut self) {
        let scale = aspect_fit_scale(
            self.canvas_width,
            self.canvas_height,
            self.config.width,
            self.config.height,
        )
        .unwrap_or([1.0, 1.0]);
        let mut bytes = [0_u8; 8];
        bytes[..4].copy_from_slice(&scale[0].to_ne_bytes());
        bytes[4..].copy_from_slice(&scale[1].to_ne_bytes());
        self.queue.write_buffer(&self.uniform_buffer, 0, &bytes);
    }
}

fn align_copy_row(row_bytes: u32) -> Option<u32> {
    row_bytes.checked_add(255).map(|value| value / 256 * 256)
}

fn create_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Arkeon canvas bind group layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(8),
                },
                count: None,
            },
        ],
    })
}

fn create_pipeline(
    device: &wgpu::Device,
    bind_group_layout: &wgpu::BindGroupLayout,
    shader: &wgpu::ShaderModule,
    surface_format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let bind_group_layouts = [Some(bind_group_layout)];
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Arkeon canvas pipeline layout"),
        bind_group_layouts: &bind_group_layouts,
        immediate_size: 0,
    });
    let targets = [Some(wgpu::ColorTargetState {
        format: surface_format,
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    })];

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Arkeon nearest-neighbor canvas pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Calcula escala uniforme por eixo para preencher a maior área sem distorcer.
#[must_use]
pub fn aspect_fit_scale(
    canvas_width: u32,
    canvas_height: u32,
    surface_width: u32,
    surface_height: u32,
) -> Option<[f32; 2]> {
    if canvas_width == 0 || canvas_height == 0 || surface_width == 0 || surface_height == 0 {
        return None;
    }

    let canvas_aspect = canvas_width as f32 / canvas_height as f32;
    let surface_aspect = surface_width as f32 / surface_height as f32;
    Some(if canvas_aspect > surface_aspect {
        [1.0, surface_aspect / canvas_aspect]
    } else {
        [canvas_aspect / surface_aspect, 1.0]
    })
}

const PRESENT_SHADER: &str = r#"
struct CanvasUniform {
    scale: vec2<f32>,
};

@group(0) @binding(0)
var canvas_texture: texture_2d<f32>;

@group(0) @binding(1)
var canvas_sampler: sampler;

@group(0) @binding(2)
var<uniform> canvas_uniform: CanvasUniform;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    let coordinates = array<vec2<f32>, 3>(
        vec2<f32>(0.0, 1.0),
        vec2<f32>(2.0, 1.0),
        vec2<f32>(0.0, -1.0),
    );

    var output: VertexOutput;
    output.position = vec4<f32>(
        positions[vertex_index] * canvas_uniform.scale,
        0.0,
        1.0,
    );
    output.uv = coordinates[vertex_index];
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return textureSampleLevel(canvas_texture, canvas_sampler, input.uv, 0.0);
}
"#;

#[cfg(test)]
mod tests {
    use super::{PresentStatus, align_copy_row, aspect_fit_scale};

    #[test]
    fn upload_rows_follow_wgpu_256_byte_alignment() {
        assert_eq!(align_copy_row(4), Some(256));
        assert_eq!(align_copy_row(1024), Some(1024));
        assert_eq!(align_copy_row(1028), Some(1280));
        assert_eq!(align_copy_row(u32::MAX), None);
    }

    #[test]
    fn aspect_fit_preserves_canvas_ratio_and_centres_by_ndc_scale() {
        assert_eq!(aspect_fit_scale(256, 384, 512, 768), Some([1.0, 1.0]));
        assert_eq!(aspect_fit_scale(256, 384, 1920, 1080), Some([0.375, 1.0]));
        assert_eq!(aspect_fit_scale(256, 384, 1080, 1920), Some([1.0, 0.84375]));
        assert_eq!(aspect_fit_scale(0, 384, 512, 768), None);
        assert_eq!(aspect_fit_scale(256, 384, 0, 768), None);
    }

    #[test]
    fn statuses_distinguish_surface_lifecycle_and_skipped_frames() {
        assert_ne!(PresentStatus::Presented, PresentStatus::Reconfigured);
        assert_ne!(PresentStatus::Unchanged, PresentStatus::Presented);
        assert_ne!(
            PresentStatus::SkippedTimeout,
            PresentStatus::SkippedOccluded
        );
        assert_ne!(
            PresentStatus::SurfaceRecreated,
            PresentStatus::PresentedSuboptimal
        );
    }
}
