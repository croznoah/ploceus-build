//! A GPU gaussian blur for CSS `backdrop-filter: blur(r)` (a gaussian with
//! σ = r). The source is box-downsampled by a power of two so the gaussian
//! stays a few texels wide, then blurred in two separable passes; egui's
//! bilinear upsampling when the result is drawn smooths the rest. Like Chromium
//! it blurs the gamma-encoded values and mirrors at the edges.
//!
//! A run is three tiny render passes (at most a quarter of the source's
//! texels each), recorded only when the caller's source changed.

use egui_wgpu::wgpu;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SLOT: u64 = 256;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    /// 1 / source size of this pass.
    texel: [f32; 2],
    /// Gaussian direction (texels).
    dir: [f32; 2],
    sigma: f32,
    radius: f32,
    /// Downsample factor (first pass).
    factor: f32,
    _pad: f32,
}

const SHADER: &str = r#"
struct P { texel: vec2<f32>, dir: vec2<f32>, sigma: f32, radius: f32, factor: f32, pad: f32 };
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
@group(0) @binding(2) var<uniform> p: P;

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

// The average of the factor × factor block of source texels under this texel:
// each bilinear tap between four texels averages a 2 × 2 quad.
@fragment fn fs_down(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let o = floor(pos.xy) * p.factor;
    let n = i32(p.factor * 0.5);
    if (n == 0) {
        return textureSampleLevel(src, smp, (o + 0.5) * p.texel, 0.0);
    }
    var acc = vec4<f32>(0.0);
    for (var j = 0; j < n; j++) {
        for (var i = 0; i < n; i++) {
            let c = o + vec2<f32>(f32(2 * i) + 1.0, f32(2 * j) + 1.0);
            acc += textureSampleLevel(src, smp, c * p.texel, 0.0);
        }
    }
    return acc / f32(n * n);
}

@fragment fn fs_gauss(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = (floor(pos.xy) + 0.5) * p.texel;
    let r = i32(p.radius);
    var acc = vec4<f32>(0.0);
    var sum = 0.0;
    for (var i = -r; i <= r; i++) {
        let x = f32(i);
        let w = exp(-x * x / (2.0 * p.sigma * p.sigma));
        acc += textureSampleLevel(src, smp, c + p.dir * p.texel * x, 0.0) * w;
        sum += w;
    }
    return acc / sum;
}
"#;

pub struct Blur {
    down: wgpu::RenderPipeline,
    gauss: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

/// One blurred copy: its textures and the egui texture that shows it.
pub struct Blurred {
    src_size: [u32; 2],
    size: [u32; 2],
    a_view: wgpu::TextureView,
    b_view: wgpu::TextureView,
    uniforms: wgpu::Buffer,
    pub tex: egui::TextureId,
    /// The part of the texture the source covers (the last texels may be partial).
    pub uv: egui::Vec2,
    /// σ in source pixels this copy was made for.
    pub sigma: f32,
}

impl Blur {
    pub fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("blur"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blur"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<Params>() as u64) },
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("blur"), bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let pipe = |fs: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("blur"),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState { format: FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                    compilation_options: Default::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("blur"),
            address_mode_u: wgpu::AddressMode::MirrorRepeat,
            address_mode_v: wgpu::AddressMode::MirrorRepeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { down: pipe("fs_down"), gauss: pipe("fs_gauss"), bgl, sampler }
    }

    /// Blur `src` (`src_size` px, gamma-encoded values) with σ = `sigma` px into
    /// `out`, (re)creating its textures as needed. Returns the egui texture.
    pub fn run(&self, rs: &egui_wgpu::RenderState, src: &wgpu::TextureView, src_size: [u32; 2], sigma: f32, out: &mut Option<Blurred>) -> egui::TextureId {
        let device = &rs.device;
        // Downsample so σ is 2–4 texels; box + bilinear upsampling add f²/4 of variance.
        let mut f = 1u32;
        while f < 8 && sigma / (f * 2) as f32 >= 2.0 {
            f *= 2;
        }
        let ff = f as f32;
        let var = if f > 1 { sigma * sigma - ff * ff / 4.0 } else { sigma * sigma };
        let s = (var.max(0.09)).sqrt() / ff;
        let size = [src_size[0].div_ceil(f).max(1), src_size[1].div_ceil(f).max(1)];
        if out.as_ref().is_none_or(|b| b.size != size) {
            let mk = || {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("blur"),
                        size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: FORMAT,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            };
            let (a_view, b_view) = (mk(), mk());
            let mut r = rs.renderer.write();
            let tex = match out.as_ref() {
                Some(old) => {
                    r.update_egui_texture_from_wgpu_texture(device, &a_view, wgpu::FilterMode::Linear, old.tex);
                    old.tex
                }
                None => r.register_native_texture(device, &a_view, wgpu::FilterMode::Linear),
            };
            let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("blur"),
                size: SLOT * 3,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            *out = Some(Blurred { src_size, size, a_view, b_view, uniforms, tex, uv: egui::Vec2::ONE, sigma });
        }
        let b = out.as_mut().unwrap();
        b.src_size = src_size;
        b.sigma = sigma;
        b.uv = egui::vec2(src_size[0] as f32 / (size[0] * f) as f32, src_size[1] as f32 / (size[1] * f) as f32);
        let radius = (s * 3.0).ceil().max(1.0);
        let texel_src = [1.0 / src_size[0] as f32, 1.0 / src_size[1] as f32];
        let texel = [1.0 / size[0] as f32, 1.0 / size[1] as f32];
        let params = [
            Params { texel: texel_src, dir: [0.0, 0.0], sigma: s, radius, factor: ff, _pad: 0.0 },
            Params { texel, dir: [1.0, 0.0], sigma: s, radius, factor: ff, _pad: 0.0 },
            Params { texel, dir: [0.0, 1.0], sigma: s, radius, factor: ff, _pad: 0.0 },
        ];
        let mut bytes = vec![0u8; (SLOT * 3) as usize];
        for (i, p) in params.iter().enumerate() {
            let pb = bytemuck::bytes_of(p);
            bytes[i * SLOT as usize..i * SLOT as usize + pb.len()].copy_from_slice(pb);
        }
        rs.queue.write_buffer(&b.uniforms, 0, &bytes);
        let bind = |view: &wgpu::TextureView, slot: u64| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("blur"),
                layout: &self.bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &b.uniforms, offset: slot * SLOT, size: wgpu::BufferSize::new(std::mem::size_of::<Params>() as u64) }),
                    },
                ],
            })
        };
        let passes = [(&self.down, bind(src, 0), &b.a_view), (&self.gauss, bind(&b.a_view, 1), &b.b_view), (&self.gauss, bind(&b.b_view, 2), &b.a_view)];
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("blur") });
        for (pipe, group, target) in &passes {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
        rs.queue.submit([enc.finish()]);
        b.tex
    }
}
