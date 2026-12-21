//! The wgpu backend: offscreen render passes, one read-back per frame.
//!
//! Passes per frame (cpu.rs does the same in the same order):
//! 1. shadow: the footprint into a mask, blurred 3 x (rows, columns);
//! 2. solid: background (with the shadow), grid lines, the solid parts' triangles (colour and
//!    linear depth), their edges as quads tested against the depth with a bias;
//! 3. ghosts: the reference parts on their own, blended over the solid parts where nearer;
//!    their edges tested against the nearer surface;
//! 4. inner contours of a silhouette, then contact shading, from the solid parts' depth;
//! 5. the `ss x ss` box filter down to the output size, read back as half floats.

use crate::{Backend, Frame, Line, Rendered};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use wgpu::util::DeviceExt;

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const LIN: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
const MASK: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const OUT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const FAR: f64 = 1e30;

pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    info: Option<wgpu::AdapterInfo>,
    max_dim: u32,
    bgl1: wgpu::BindGroupLayout,
    bgl0: wgpu::BindGroupLayout,
    tri: wgpu::RenderPipeline,
    grid: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    mask: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    bg: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    contact: wgpu::RenderPipeline,
    outline: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    dummy: wgpu::TextureView,
    /// Intermediate targets by (width, height, role), reused across frames and calls; held
    /// while a batch is encoded and submitted.
    pool: Mutex<HashMap<(usize, usize, &'static str), wgpu::TextureView>>,
}

/// The process's GPU, made on first use; `None` when there is no adapter (or `PLOCEUS_RENDER=cpu`
/// was set before first use).
pub fn shared() -> Option<&'static Gpu> {
    static GPU: OnceLock<Option<Gpu>> = OnceLock::new();
    GPU.get_or_init(|| if std::env::var("PLOCEUS_RENDER").is_ok_and(|v| v.eq_ignore_ascii_case("cpu")) { None } else { Gpu::new() }).as_ref()
}

impl Gpu {
    /// A device of its own: the best adapter that can render every target format the
    /// passes use (a discrete or integrated GPU first; a software one only with
    /// `PLOCEUS_RENDER=gpu`).
    pub fn new() -> Option<Gpu> {
        // Vulkan, Metal or DX12 first; GL (slow to start, and downlevel) only when they have
        // nothing usable.
        let primary = Gpu::pick(wgpu::Backends::PRIMARY);
        primary.or_else(|| Gpu::pick(wgpu::Backends::GL))
    }

    fn pick(backends: wgpu::Backends) -> Option<Gpu> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
        desc.backends &= backends;
        if desc.backends.is_empty() {
            return None;
        }
        let instance = wgpu::Instance::new(desc);
        let mut adapters = pollster::block_on(instance.enumerate_adapters(backends));
        let rank = |a: &wgpu::Adapter| {
            let i = a.get_info();
            let kind = match i.device_type {
                wgpu::DeviceType::DiscreteGpu => 0,
                wgpu::DeviceType::IntegratedGpu => 1,
                wgpu::DeviceType::VirtualGpu => 2,
                wgpu::DeviceType::Other => 3,
                wgpu::DeviceType::Cpu => 4,
            };
            // Vulkan, Metal and DX12 before GL.
            (kind, (i.backend == wgpu::Backend::Gl) as u8)
        };
        adapters.sort_by_key(rank);
        // A software rasteriser (llvmpipe, WARP) is slower than the CPU backend's own passes:
        // only used when asked for (`PLOCEUS_RENDER=gpu`).
        let want_software = crate::forced() == Some(Backend::Gpu);
        for adapter in adapters {
            if adapter.get_info().device_type == wgpu::DeviceType::Cpu && !want_software {
                continue;
            }
            let renders = |f: wgpu::TextureFormat| adapter.get_texture_format_features(f).allowed_usages.contains(wgpu::TextureUsages::RENDER_ATTACHMENT);
            if ![COLOR, LIN, MASK, OUT, DEPTH].into_iter().all(renders) {
                continue;
            }
            let info = adapter.get_info();
            let limits = adapter.limits();
            let Ok((device, queue)) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("ploceus-render"),
                required_features: wgpu::Features::empty(),
                required_limits: limits.clone(),
                ..Default::default()
            })) else {
                continue;
            };
            // Errors are caught by error scopes and become `Err`s; none may panic.
            device.on_uncaptured_error(std::sync::Arc::new(|_| {}));
            let Ok(mut g) = Gpu::from_device(device, queue) else { continue };
            g.info = Some(info);
            g.max_dim = limits.max_texture_dimension_2d;
            return Some(g);
        }
        None
    }

    /// Draw on a device someone else made (the app's): pipelines are built on it once. Fails
    /// when the device cannot build them (a downlevel adapter that cannot render to R32Float).
    pub fn from_device(device: wgpu::Device, queue: wgpu::Queue) -> Result<Gpu, String> {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let max_dim = device.limits().max_texture_dimension_2d;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("ploceus-render"), source: wgpu::ShaderSource::Wgsl(include_str!("render.wgsl").into()) });
        let uniform = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let tex = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let bgl0 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("frame"), entries: &[uniform(0)] });
        let bgl1 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("pass"), entries: &[tex(0), tex(1), tex(2), tex(3), uniform(4)] });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("ploceus-render"), bind_group_layouts: &[Some(&bgl0), Some(&bgl1)], immediate_size: 0 });
        let f3 = |location: u32, offset: u64| wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset, shader_location: location };
        let tri_attrs = [f3(0, 0), f3(1, 12), f3(2, 24)];
        let flat_attrs = [f3(0, 0), f3(1, 12)];
        let tri_layout = wgpu::VertexBufferLayout { array_stride: 36, step_mode: wgpu::VertexStepMode::Vertex, attributes: &tri_attrs };
        let flat_layout = wgpu::VertexBufferLayout { array_stride: 24, step_mode: wgpu::VertexStepMode::Vertex, attributes: &flat_attrs };
        // A line is one instance: both ends (x, y, depth), colour, thickness and bias.
        let line_attrs = [f3(0, 0), f3(1, 12), f3(2, 24), wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 36, shader_location: 3 }];
        let line_layout = wgpu::VertexBufferLayout { array_stride: 44, step_mode: wgpu::VertexStepMode::Instance, attributes: &line_attrs };
        let all = wgpu::ColorWrites::ALL;
        let none = wgpu::ColorWrites::empty();
        let target = |format, write_mask| Some(wgpu::ColorTargetState { format, blend: None, write_mask });
        let pipe = |label: &str, vs: &str, fs: &str, buffers: &[Option<wgpu::VertexBufferLayout>], targets: &[Option<wgpu::ColorTargetState>], depth: Option<(bool, wgpu::CompareFunction)>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(vs), buffers, compilation_options: Default::default() },
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
                depth_stencil: depth.map(|(write, compare)| wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(fs), targets, compilation_options: Default::default() }),
                multiview_mask: None,
                cache: None,
            })
        };
        use wgpu::CompareFunction as C;
        let tri = pipe("tri", "vs_tri", "fs_tri", &[Some(tri_layout)], &[target(COLOR, all), target(LIN, all)], Some((true, C::Less)));
        let grid = pipe("grid", "vs_flat", "fs_flat", &[Some(flat_layout.clone())], &[target(COLOR, all), target(LIN, none)], Some((false, C::Always)));
        let line = pipe("line", "vs_line", "fs_flat", &[Some(line_layout)], &[target(COLOR, all), target(LIN, none)], Some((false, C::LessEqual)));
        let mask = pipe("mask", "vs_flat", "fs_mask", &[Some(flat_layout)], &[target(MASK, all)], None);
        let blur = pipe("blur", "vs_full", "fs_blur", &[], &[target(MASK, all)], None);
        let bg = pipe("bg", "vs_full", "fs_bg", &[], &[target(COLOR, all), target(LIN, all)], Some((false, C::Always)));
        let composite = pipe("composite", "vs_full", "fs_composite", &[], &[target(COLOR, all), target(LIN, all)], Some((true, C::Always)));
        let contact = pipe("contact", "vs_full", "fs_contact", &[], &[target(COLOR, all)], None);
        let outline = pipe("outline", "vs_full", "fs_outline", &[], &[target(COLOR, all)], None);
        let down = pipe("down", "vs_full", "fs_down", &[], &[target(OUT, all)], None);
        let dummy = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("dummy"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: MASK,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        if let Some(e) = pollster::block_on(scope.pop()) {
            return Err(e.to_string());
        }
        Ok(Gpu { device, queue, info: None, max_dim, bgl0, bgl1, tri, grid, line, mask, blur, bg, composite, contact, outline, down, dummy, pool: Mutex::new(HashMap::new()) })
    }

    /// "name (backend, type)" of the adapter, when this made its own device.
    pub fn describe(&self) -> String {
        match &self.info {
            Some(i) => format!("{} ({:?}, {:?})", i.name, i.backend, i.device_type),
            None => "shared device".into(),
        }
    }

    /// Is the adapter a software rasteriser (lavapipe, llvmpipe, WARP)?
    pub fn is_software(&self) -> bool {
        self.info.as_ref().is_some_and(|i| i.device_type == wgpu::DeviceType::Cpu)
    }

    pub fn render_all(&self, frames: &[Frame]) -> Result<Vec<Rendered>, String> {
        for f in frames {
            let big = f.w.max(f.h) as u32;
            if big > self.max_dim {
                return Err(format!("a {} x {} frame is larger than the GPU's {} px textures", f.w, f.h, self.max_dim));
            }
        }
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let oom = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("ploceus-render") });
        let mut reads = Vec::new();
        let mut keep = Vec::new();
        let index = {
            let mut pool = self.pool.lock().unwrap_or_else(|e| e.into_inner());
            // A few sizes at most (a sheet's panels share one): past that, start over.
            let sizes: std::collections::HashSet<(usize, usize)> = pool.keys().map(|k| (k.0, k.1)).collect();
            if sizes.len() > 3 {
                pool.clear();
            }
            for f in frames {
                reads.push(self.encode(&mut enc, f, &mut keep, &mut pool));
            }
            self.queue.submit([enc.finish()])
        };
        for (buf, ..) in &reads {
            buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        }
        self.device.poll(wgpu::PollType::Wait { submission_index: Some(index), timeout: Some(std::time::Duration::from_secs(20)) }).map_err(|e| e.to_string())?;
        if let Some(e) = pollster::block_on(oom.pop()) {
            return Err(e.to_string());
        }
        if let Some(e) = pollster::block_on(scope.pop()) {
            return Err(e.to_string());
        }
        drop(keep);
        // One copy each out of the mapped memory; the conversion to floats (and the page
        // faults of its fresh buffers) is spread over threads, one per frame.
        let mut raw = Vec::with_capacity(reads.len());
        for (buf, ow, oh, row) in reads {
            let data = buf.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
            let bytes: Vec<u8> = data.as_ref().to_vec();
            drop(data);
            buf.unmap();
            raw.push((bytes, ow, oh, row));
        }
        let convert = |(bytes, ow, oh, row): &(Vec<u8>, usize, usize, usize)| {
            let mut rgb = Vec::with_capacity(ow * oh);
            for line in bytes.chunks_exact(*row).take(*oh) {
                rgb.extend(line[..ow * 4].chunks_exact(4).map(|p| [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]));
            }
            Rendered { w: *ow, h: *oh, rgb, backend: Backend::Gpu }
        };
        let out: Vec<Rendered> = if raw.len() == 1 {
            raw.iter().map(convert).collect()
        } else {
            std::thread::scope(|sc| {
                let handles: Vec<_> = raw.iter().map(|r| sc.spawn(move || convert(r))).collect();
                handles.into_iter().map(|h| h.join().unwrap()).collect()
            })
        };
        Ok(out)
    }

    /// A pooled intermediate target.
    fn target(&self, pool: &mut HashMap<(usize, usize, &'static str), wgpu::TextureView>, label: &'static str, w: usize, h: usize, format: wgpu::TextureFormat) -> wgpu::TextureView {
        pool.entry((w, h, label)).or_insert_with(|| self.texture(label, w, h, format, false)).clone()
    }

    fn texture(&self, label: &str, w: usize, h: usize, format: wgpu::TextureFormat, copy: bool) -> wgpu::TextureView {
        let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        if copy {
            usage |= wgpu::TextureUsages::COPY_SRC;
        }
        self.device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w.max(1) as u32, height: h.max(1) as u32, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
            .create_view(&Default::default())
    }

    fn pass_group(&self, t: [&wgpu::TextureView; 4], params: &wgpu::Buffer) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.bgl1,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(t[0]) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(t[1]) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(t[2]) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(t[3]) },
                wgpu::BindGroupEntry { binding: 4, resource: params.as_entire_binding() },
            ],
        })
    }

    fn params(&self, v: [i32; 4]) -> wgpu::Buffer {
        self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&v), usage: wgpu::BufferUsages::UNIFORM })
    }

    fn vertices(&self, data: &[f32]) -> Option<wgpu::Buffer> {
        (!data.is_empty()).then(|| self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(data), usage: wgpu::BufferUsages::VERTEX }))
    }

    /// Encode one frame's passes; returns the read-back buffer, the output size and its row pitch.
    fn encode(&self, enc: &mut wgpu::CommandEncoder, f: &Frame, keep: &mut Vec<wgpu::BindGroup>, pool: &mut HashMap<(usize, usize, &'static str), wgpu::TextureView>) -> (wgpu::Buffer, usize, usize, usize) {
        let (w, h, ss) = (f.w.max(1), f.h.max(1), f.ss.max(1));
        let (ow, oh) = ((w / ss).max(1), (h / ss).max(1));
        // Depth range: every surface and every line (less its bias) maps into 0..1.
        let (mut dlo, mut dhi) = (f64::INFINITY, f64::NEG_INFINITY);
        for t in f.solid.iter().chain(&f.ghost) {
            for p in &t.px {
                dlo = dlo.min(p[2]);
                dhi = dhi.max(p[2]);
            }
        }
        for l in f.solid_lines.iter().chain(&f.ghost_lines) {
            for d in [l.a[2], l.b[2]] {
                dlo = dlo.min(d - l.bias);
                dhi = dhi.max(d);
            }
        }
        if !dlo.is_finite() {
            (dlo, dhi) = (0.0, 1.0);
        }
        let pad = 1.0 + (dhi - dlo) * 0.01;
        let (dlo, dhi) = (dlo - pad, dhi + pad);
        let clip = f.clip.map_or([-1.0, 0.0, 0.0], |c| [c.axis as f32, c.at as f32, if c.above { 1.0 } else { 0.0 }]);
        let strength = f.shadow.as_ref().map_or(0.0, |s| s.strength);
        let ol = f.outline.map_or([0.0; 4], |o| [o.color[0], o.color[1], o.color[2], o.scale as f32]);
        let u: [f32; 20] = [
            w as f32,
            h as f32,
            dlo as f32,
            (1.0 / (dhi - dlo)) as f32,
            f.background[0],
            f.background[1],
            f.background[2],
            strength,
            clip[0],
            clip[1],
            clip[2],
            f.ghost_alpha,
            f.contact.unwrap_or(0.0) as f32,
            ss as f32,
            if f.shadow.is_some() { 1.0 } else { 0.0 },
            0.0,
            ol[0],
            ol[1],
            ol[2],
            ol[3],
        ];
        let ubuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("frame"), contents: bytemuck::cast_slice(&u), usage: wgpu::BufferUsages::UNIFORM });
        let g0 = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.bgl0, entries: &[wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() }] });
        let zero = self.params([0; 4]);
        let d = &self.dummy;


        // 1. Shadow mask.
        let mut mask_view = None;
        if let Some(s) = &f.shadow {
            let a = self.target(pool, "mask a", w, h, MASK);
            let b = self.target(pool, "mask b", w, h, MASK);
            let verts: Vec<f32> = s.tris.iter().flat_map(|t| t.iter().flat_map(|p| [p[0] as f32, p[1] as f32, dlo as f32, 0.0, 0.0, 0.0])).collect();
            {
                let mut pass = begin(enc, &a, None, None, false);
                if let Some(vb) = self.vertices(&verts) {
                    let g1 = self.pass_group([d, d, d, d], &zero);
                    pass.set_pipeline(&self.mask);
                    pass.set_bind_group(0, &g0, &[]);
                    pass.set_bind_group(1, &g1, &[]);
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.draw(0..(verts.len() / 6) as u32, 0..1);
                    keep.push(g1);
                }
            }
            let r = s.radius as i32;
            let hp = self.params([1, 0, r, 0]);
            let vp = self.params([0, 1, r, 0]);
            for _ in 0..3 {
                for (src, dst, params) in [(&a, &b, &hp), (&b, &a, &vp)] {
                    let g1 = self.pass_group([src, d, d, d], params);
                    let mut pass = begin(enc, dst, None, None, false);
                    pass.set_pipeline(&self.blur);
                    pass.set_bind_group(0, &g0, &[]);
                    pass.set_bind_group(1, &g1, &[]);
                    pass.draw(0..3, 0..1);
                    drop(pass);
                    keep.push(g1);
                }
            }
            mask_view = Some(a);
        }

        // 2. Solid parts.
        let color_a = self.target(pool, "color a", w, h, COLOR);
        let lin_a = self.target(pool, "depth a", w, h, LIN);
        let depth_a = self.target(pool, "z a", w, h, DEPTH);
        let grid: Vec<f32> = f
            .grid
            .iter()
            .flat_map(|g| {
                let (x0, y0, x1, y1) = if g.vertical {
                    let x = g.at.min(w - 1) as f32;
                    (x, 0.0, x + 1.0, h as f32)
                } else {
                    let y = g.at.min(h - 1) as f32;
                    (0.0, y, w as f32, y + 1.0)
                };
                quad([x0, y0], [x1, y0], [x1, y1], [x0, y1], dlo as f32, dlo as f32, g.color)
            })
            .collect();
        let tris: Vec<f32> = tri_vertices(&f.solid);
        let lines: Vec<f32> = f.solid_lines.iter().flat_map(line_instance).collect();
        {
            let g1 = self.pass_group([mask_view.as_ref().unwrap_or(d), d, d, d], &zero);
            let empty = self.pass_group([d, d, d, d], &zero);
            let mut pass = begin(enc, &color_a, Some(&lin_a), Some(&depth_a), true);
            pass.set_bind_group(0, &g0, &[]);
            pass.set_bind_group(1, &g1, &[]);
            pass.set_pipeline(&self.bg);
            pass.draw(0..3, 0..1);
            pass.set_bind_group(1, &empty, &[]);
            for (pipe, data, stride) in [(&self.grid, &grid, 6), (&self.tri, &tris, 9)] {
                if let Some(vb) = self.vertices(data) {
                    pass.set_pipeline(pipe);
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.draw(0..(data.len() / stride) as u32, 0..1);
                }
            }
            if let Some(vb) = self.vertices(&lines) {
                pass.set_pipeline(&self.line);
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.draw(0..6, 0..(lines.len() / 11) as u32);
            }
            drop(pass);
            keep.push(g1);
            keep.push(empty);
        }
        let mut current = color_a.clone();

        // 3. Ghosts.
        if !f.ghost.is_empty() {
            let color_g = self.target(pool, "color g", w, h, COLOR);
            let lin_g = self.target(pool, "depth g", w, h, LIN);
            let depth_g = self.target(pool, "z g", w, h, DEPTH);
            let empty = self.pass_group([d, d, d, d], &zero);
            let gt = tri_vertices(&f.ghost);
            {
                let mut pass = begin(enc, &color_g, Some(&lin_g), Some(&depth_g), true);
                pass.set_bind_group(0, &g0, &[]);
                pass.set_bind_group(1, &empty, &[]);
                if let Some(vb) = self.vertices(&gt) {
                    pass.set_pipeline(&self.tri);
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.draw(0..(gt.len() / 9) as u32, 0..1);
                }
            }
            let color_b = self.target(pool, "color b", w, h, COLOR);
            let lin_b = self.target(pool, "depth b", w, h, LIN);
            let depth_b = self.target(pool, "z b", w, h, DEPTH);
            let g1 = self.pass_group([&color_a, &lin_a, &color_g, &lin_g], &zero);
            let gl: Vec<f32> = f.ghost_lines.iter().flat_map(line_instance).collect();
            {
                let mut pass = begin(enc, &color_b, Some(&lin_b), Some(&depth_b), true);
                pass.set_bind_group(0, &g0, &[]);
                pass.set_bind_group(1, &g1, &[]);
                pass.set_pipeline(&self.composite);
                pass.draw(0..3, 0..1);
                pass.set_bind_group(1, &empty, &[]);
                if let Some(vb) = self.vertices(&gl) {
                    pass.set_pipeline(&self.line);
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.draw(0..6, 0..(gl.len() / 11) as u32);
                }
            }
            keep.push(g1);
            keep.push(empty);
            current = color_b;
        }

        // 4a. Inner contours of a silhouette.
        if f.outline.is_some() {
            let color_o = self.target(pool, "color o", w, h, COLOR);
            let g1 = self.pass_group([&current, &lin_a, d, d], &zero);
            {
                let mut pass = begin(enc, &color_o, None, None, false);
                pass.set_bind_group(0, &g0, &[]);
                pass.set_bind_group(1, &g1, &[]);
                pass.set_pipeline(&self.outline);
                pass.draw(0..3, 0..1);
            }
            keep.push(g1);
            current = color_o;
        }

        // 4. Contact shading.
        if f.contact.is_some() {
            let color_c = self.target(pool, "color c", w, h, COLOR);
            let g1 = self.pass_group([&current, &lin_a, d, d], &zero);
            {
                let mut pass = begin(enc, &color_c, None, None, false);
                pass.set_bind_group(0, &g0, &[]);
                pass.set_bind_group(1, &g1, &[]);
                pass.set_pipeline(&self.contact);
                pass.draw(0..3, 0..1);
            }
            keep.push(g1);
            current = color_c;
        }

        // 5. Down to the output size, and read back.
        let out_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("out"),
            size: wgpu::Extent3d { width: ow as u32, height: oh as u32, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: OUT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let out_view = out_tex.create_view(&Default::default());
        let g1 = self.pass_group([&current, d, d, d], &zero);
        {
            let mut pass = begin(enc, &out_view, None, None, false);
            pass.set_bind_group(0, &g0, &[]);
            pass.set_bind_group(1, &g1, &[]);
            pass.set_pipeline(&self.down);
            pass.draw(0..3, 0..1);
        }
        keep.push(g1);
        keep.push(g0);
        let row = (ow * 4).div_ceil(256) * 256;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("read back"), size: (row * oh) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &out_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row as u32), rows_per_image: Some(oh as u32) } },
            wgpu::Extent3d { width: ow as u32, height: oh as u32, depth_or_array_layers: 1 },
        );
        (buf, ow, oh, row)
    }
}

/// A render pass that clears its targets (the linear depth to far when `clear_lin`).
fn begin(enc: &mut wgpu::CommandEncoder, color: &wgpu::TextureView, lin: Option<&wgpu::TextureView>, depth: Option<&wgpu::TextureView>, clear_lin: bool) -> wgpu::RenderPass<'static> {
    let mut atts = vec![Some(wgpu::RenderPassColorAttachment {
        view: color,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
    })];
    if let Some(l) = lin {
        atts.push(Some(wgpu::RenderPassColorAttachment {
            view: l,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(if clear_lin { wgpu::Color { r: FAR, g: 0.0, b: 0.0, a: 0.0 } } else { wgpu::Color::BLACK }), store: wgpu::StoreOp::Store },
        }));
    }
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &atts,
        depth_stencil_attachment: depth.map(|v| wgpu::RenderPassDepthStencilAttachment { view: v, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
    .forget_lifetime()
}

fn tri_vertices(tris: &[crate::Tri]) -> Vec<f32> {
    let mut v = Vec::with_capacity(tris.len() * 27);
    for t in tris {
        for k in 0..3 {
            v.extend(t.px[k].map(|x| x as f32));
            v.extend(t.world[k].map(|x| x as f32));
            v.extend(t.colors[k]);
        }
    }
    v
}

/// Two triangles a-b-c, a-c-d, with depths `da` at a/d and `db` at b/c.
fn quad(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2], da: f32, db: f32, col: [f32; 3]) -> Vec<f32> {
    let v = |p: [f32; 2], z: f32| [p[0], p[1], z, col[0], col[1], col[2]];
    [v(a, da), v(b, db), v(c, db), v(a, da), v(c, db), v(d, da)].concat()
}

/// A line instance: the vertex shader makes it a quad of its thickness, lengthened by half of
/// it at each end (the CPU stamps discs along it), at its depth less its bias.
fn line_instance(l: &Line) -> [f32; 11] {
    let (a, b) = (l.a.map(|x| x as f32), l.b.map(|x| x as f32));
    [a[0], a[1], a[2], b[0], b[1], b[2], l.color[0], l.color[1], l.color[2], l.thick as f32, l.bias as f32]
}
