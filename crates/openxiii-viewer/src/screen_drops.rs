//! Water drops on the screen while it snows or rains (improved build, Enhanced graphics).
//!
//! The Xbox version of XIII adds this to FD3DRenderInterface::Apply2DEffect (default.xbe
//! 0x1C4C50): when the weather (RndCubeSpr) is on, it calls 0x1C3FB0 after the other screen
//! effects, before the HUD. That function keeps up to 60 drops on a 640 × 480 screen, in real time
//! (rdtsc), and draws each one as a small lens that shows the frame in miniature (pixel shader
//! texm3x2pad / texm3x2tex on a 32 × 32 normal map made at start-up, 0x1C46A0). The PC version has
//! none of it. Here the same rules run on their own random numbers (the Xbox draws them from
//! appFrand, shared with the scripts), so the game itself is not changed.

use std::time::Instant;

/// Most drops on the screen at once (loop bound 0xF0 / 4).
pub const MAX_DROPS: usize = 60;
/// Size of the Xbox screen the drops live on.
const SCREEN: [f32; 2] = [640.0, 480.0];

/// One drop, in pixels of the 640 × 480 screen.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Drop {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    life: f32,
    speed: f32,
}

/// A drop to draw: its rectangle (x0, y0, x1, y1) on the 640 × 480 screen and vertex alpha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DropQuad {
    pub rect: [f32; 4],
    pub alpha: u8,
}

/// Small xorshift generator: the drops never touch the game's random numbers.
#[derive(Debug, Clone)]
struct Random(u32);

impl Random {
    fn frand(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// The drops of one view (the Xbox keeps a single set in static variables).
#[derive(Debug, Clone)]
pub struct DropSet {
    drops: [Drop; MAX_DROPS],
    /// Drops in use (0x523F78): grows at once to the wanted number, shrinks one drop at a time.
    live: usize,
    started: bool,
    last: Option<Instant>,
    random: Random,
}

impl DropSet {
    pub fn new(seed: u32) -> Self {
        DropSet { drops: [Drop::default(); MAX_DROPS], live: 0, started: false, last: None, random: Random(seed | 1) }
    }

    /// A new drop (0x1C4380 / 0x1C4515): place, size, life and speed, in that order.
    fn spawn(&mut self, i: usize) {
        let x = self.random.frand() * SCREEN[0];
        let y = self.random.frand() * SCREEN[1];
        let size = self.random.frand() * 10.0 + 5.0;
        let life = self.random.frand() * 5.0;
        let speed = self.random.frand() * 40.0;
        self.drops[i] = Drop { x, y, w: size, h: size, life, speed };
    }

    /// One frame, `dt` seconds after the last one: `forward_z` is the up component of the
    /// view direction (CameraToWorld's third row), `sheltered` true when the camera is inside an
    /// exclusion box of the weather. Returns the drops to draw, last one first, as the Xbox does.
    pub fn step(&mut self, dt: f32, forward_z: f32, sheltered: bool) -> Vec<DropQuad> {
        if !self.started {
            self.started = true;
            for i in 0..MAX_DROPS {
                self.spawn(i);
            }
        }
        // Looking up brings more drops and slows them; looking down brings none.
        let slide = 1.0 - forward_z.abs();
        let rain = (forward_z + 0.25).clamp(0.0, 1.0);
        let wanted = if sheltered { 0 } else { ((MAX_DROPS as f32 * rain) as usize).min(MAX_DROPS) };
        if self.live < wanted {
            self.live = wanted;
        }
        let fade = (2.0 - rain) * dt;
        let mut out = Vec::with_capacity(self.live);
        let mut i = self.live;
        while i > 0 {
            i -= 1;
            self.drops[i].life -= fade;
            if self.drops[i].life < 0.0 {
                self.drops[i].life = 0.0;
                if self.live > wanted && i == self.live - 1 {
                    self.live -= 1;
                }
                if self.live == wanted {
                    self.spawn(i);
                }
            } else {
                let d = &mut self.drops[i];
                let m = slide * d.speed * dt;
                d.y += m;
                d.h += m * 0.125;
            }
            let d = self.drops[i];
            let alpha = ((d.life * 255.0) as u32).min(255) as u8;
            out.push(DropQuad { rect: [d.x, d.y, d.x + d.w, d.y + d.h], alpha });
        }
        out
    }

    /// `step` with the real time since the last call.
    pub fn step_now(&mut self, forward_z: f32, sheltered: bool) -> Vec<DropQuad> {
        let now = Instant::now();
        let dt = self.last.map_or(0.0, |t| (now - t).as_secs_f32());
        self.last = Some(now);
        self.step(dt, forward_z, sheltered)
    }
}

/// Texels of the drop's normal map (0x1C47C1): 32 × 32 RGBA, red and green the sine of the
/// position across the drop, blue full, alpha a disc that fades out between r² = 0.8 and 1.
pub fn normal_map() -> Vec<u8> {
    let mut out = Vec::with_capacity(32 * 32 * 4);
    for row in 0..32i32 {
        let a = (row - 16) as f32 * 0.0625;
        for col in 0..32i32 {
            let b = (col - 16) as f32 * 0.0625;
            let r2 = a * a + b * b;
            let alpha = if r2 > 1.0 {
                0
            } else if r2 <= 0.8 {
                255
            } else {
                ((1.0 - r2) * 1275.0) as u8
            };
            let x = ((b * std::f32::consts::FRAC_PI_2).sin() * 127.0 + 128.0) as u8;
            let y = ((a * std::f32::consts::FRAC_PI_2).sin() * 127.0 + 128.0) as u8;
            out.extend([x, y, 255, alpha]);
        }
    }
    out
}

/// Vertex of a drop: position in clip space, normal-map coordinates, the two rows of the
/// texm3x2 lookup (dot products with the normal give the frame coordinates), alpha.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct DropVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    row_u: [f32; 3],
    row_v: [f32; 3],
    alpha: f32,
}

/// The four vertices of a drop (0x1C3060): a trapezoid whose top is narrowed by a quarter of
/// the width on each side, normal map over it, lookup rows (W / 128, 0, centre x / 640) and
/// (0, H / 128, centre y / 480). Positions and lookups go from the 640 × 480 screen to the view
/// `view` (pixels of the frame) and its picture in the source texture `src` (normalised):
/// the drops' sizes and lenses follow the height, so they stay round on a wide screen.
fn drop_vertices(q: &DropQuad, view: [f32; 4], frame: (u32, u32), src: [f32; 4]) -> [DropVertex; 4] {
    let [x0, y0, x1, y1] = q.rect;
    let s = view[3] / SCREEN[1];
    let cx = (x0 + x1) * 0.5 * view[2] / SCREEN[0];
    let cy = (y0 + y1) * 0.5 * s;
    let (w, h) = ((x1 - x0) * s, (y1 - y0) * s);
    let (l, r, t, b) = (cx - w * 0.5, cx + w * 0.5, cy - h * 0.5, cy + h * 0.5);
    let clip = |x: f32, y: f32| [(view[0] + x) / frame.0 as f32 * 2.0 - 1.0, 1.0 - (view[1] + y) / frame.1 as f32 * 2.0];
    // Lens: W / 128 of the screen's width and H / 128 of its height, that is 5 drop widths and
    // 3.75 drop heights in pixels.
    let (lens_x, lens_y) = (w * 5.0 / view[2] * src[2], h * 3.75 / view[3] * src[3]);
    let row_u = [lens_x, 0.0, src[0] + cx / view[2] * src[2]];
    let row_v = [0.0, lens_y, src[1] + cy / view[3] * src[3]];
    let alpha = q.alpha as f32 / 255.0;
    let v = |p: [f32; 2], uv: [f32; 2]| DropVertex { pos: p, uv, row_u, row_v, alpha };
    [v(clip(l + w * 0.25, t), [0.0, 0.0]), v(clip(l, b), [0.0, 1.0]), v(clip(r, b), [1.0, 1.0]), v(clip(r - w * 0.25, t), [1.0, 0.0])]
}

const SHADER: &str = r#"
struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) row_u: vec3<f32>,
    @location(2) row_v: vec3<f32>,
    @location(3) alpha: f32,
};
@group(0) @binding(0) var normal_tex: texture_2d<f32>;
@group(0) @binding(1) var frame_tex: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;

@vertex
fn vs_main(@location(0) pos: vec2<f32>, @location(1) uv: vec2<f32>, @location(2) row_u: vec3<f32>, @location(3) row_v: vec3<f32>, @location(4) alpha: f32) -> VsOut {
    var o: VsOut;
    o.pos = vec4<f32>(pos, 0.0, 1.0);
    o.uv = uv;
    o.row_u = row_u;
    o.row_v = row_v;
    o.alpha = alpha;
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let t0 = textureSample(normal_tex, smp, i.uv);
    // t0_bx2, then texm3x2pad / texm3x2tex.
    let n = t0.rgb * 2.0 - 1.0;
    let at = vec2<f32>(dot(i.row_u, n), dot(i.row_v, n));
    let c = textureSample(frame_tex, smp, at);
    return vec4<f32>(c.rgb, t0.a * i.alpha);
}
"#;

/// GPU side: pipeline, normal map, vertex buffer.
pub struct DropsRenderer {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    normal: wgpu::TextureView,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
}

impl DropsRenderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("screen drops"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("screen drops"),
            entries: &[
                tex_entry(0),
                tex_entry(1),
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("screen drops"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x3, 3 => Float32x3, 4 => Float32];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("screen drops"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<DropVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes })],
            },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                // D3DRS_SRCBLEND SRCALPHA, D3DRS_DESTBLEND INVSRCALPHA (0x1C41D3 … 0x1C4209).
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        // Linear filtering, clamped addressing (texture stage states of 0x1C4224 … 0x1C42B6).
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("screen drops"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let extent = wgpu::Extent3d { width: 32, height: 32, depth_or_array_layers: 1 };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("screen drops: normal map"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &normal_map(),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(32 * 4), rows_per_image: Some(32) },
            extent,
        );
        let normal = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let vertices = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screen drops"),
            size: (MAX_DROPS * 4 * std::mem::size_of::<DropVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Two triangles per drop (0, 1, 2) and (0, 2, 3), as a fan of the four vertices.
        let index_data: Vec<u16> = (0..MAX_DROPS as u16).flat_map(|k| [0u16, 1, 2, 0, 2, 3].map(|i| k * 4 + i)).collect();
        let indices = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screen drops"),
            size: (index_data.len() * 2) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&indices, 0, bytemuck::cast_slice(&index_data));
        DropsRenderer { pipeline, layout, sampler, normal, vertices, indices }
    }

    /// Draws `drops` over the view `view` (pixels of `frame`, a frame of `frame_size`), each lens
    /// reading `source`, whose rectangle `src` (normalised) holds the view's picture before the HUD.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::TextureView,
        frame_size: (u32, u32),
        source: &wgpu::TextureView,
        src: [f32; 4],
        view: [f32; 4],
        drops: &[DropQuad],
    ) {
        let drops = &drops[..drops.len().min(MAX_DROPS)];
        if drops.is_empty() {
            return;
        }
        let data: Vec<DropVertex> = drops.iter().flat_map(|q| drop_vertices(q, view, frame_size, src)).collect();
        queue.write_buffer(&self.vertices, 0, bytemuck::cast_slice(&data));
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("screen drops"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&self.normal) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(source) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("screen drops"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: frame,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let (fw, fh) = (frame_size.0 as f32, frame_size.1 as f32);
        let x = view[0].clamp(0.0, (fw - 1.0).max(0.0));
        let y = view[1].clamp(0.0, (fh - 1.0).max(0.0));
        let w = view[2].min(fw - x).max(1.0);
        let h = view[3].min(fh - y).max(1.0);
        pass.set_scissor_rect(x as u32, y as u32, w as u32, h as u32);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint16);
        pass.draw_indexed(0..(drops.len() * 6) as u32, 0, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looking_up_fills_the_screen_and_looking_down_brings_no_new_drop() {
        let mut up = DropSet::new(7);
        assert_eq!(up.step(0.0, 1.0, false).len(), MAX_DROPS);
        let mut ahead = DropSet::new(7);
        assert_eq!(ahead.step(0.0, 0.0, false).len(), 15);
        let mut down = DropSet::new(7);
        assert!(down.step(0.0, -1.0, false).is_empty());
        let mut inside = DropSet::new(7);
        assert!(inside.step(0.0, 1.0, true).is_empty());
    }

    #[test]
    fn drops_slide_down_grow_and_fade() {
        let mut s = DropSet::new(3);
        s.step(0.0, 0.0, false);
        let before = s.drops;
        let out = s.step(0.1, 0.0, false);
        for k in 0..s.live {
            let (a, b) = (before[k], s.drops[k]);
            if a.life - 0.175 >= 0.0 {
                assert!((b.life - (a.life - 0.175)).abs() < 1e-5);
                assert!((b.y - (a.y + a.speed * 0.1)).abs() < 1e-4);
                assert!((b.h - (a.h + a.speed * 0.1 * 0.125)).abs() < 1e-4);
                assert_eq!(b.w, a.w);
            }
        }
        // Last drop first, alpha from the life left (opaque above one second).
        assert_eq!(out.len(), 15);
        let last = s.drops[14];
        assert_eq!(out[0].alpha, ((last.life * 255.0) as u32).min(255) as u8);
    }

    #[test]
    fn a_shrinking_set_drops_its_last_drop_once_it_dies() {
        let mut s = DropSet::new(11);
        s.step(0.0, 1.0, false);
        assert_eq!(s.live, MAX_DROPS);
        // Under shelter: no drop is replaced and the set shrinks from its end as drops die.
        for _ in 0..100 {
            s.step(0.1, 1.0, true);
        }
        assert_eq!(s.live, 0);
    }

    #[test]
    fn normal_map_is_a_disc_with_a_soft_edge() {
        let t = normal_map();
        let at = |x: usize, y: usize| &t[(y * 32 + x) * 4..(y * 32 + x) * 4 + 4];
        assert_eq!(at(16, 16), &[128, 128, 255, 255]);
        assert_eq!(at(0, 0)[3], 0);
        // Right of the centre the normal points right (red above 128), below it points down.
        assert!(at(28, 16)[0] > 200 && at(16, 28)[1] > 200);
        assert!(at(4, 16)[0] < 60);
        // r² = 0.878 at (31, 16): faded (1 − r²) × 1275.
        assert_eq!(at(31, 16)[3], ((1.0 - 0.878_906_25f32) * 1275.0) as u8);
    }

    #[test]
    fn a_drop_is_a_trapezoid_with_the_xbox_lens_on_a_640_by_480_view() {
        let q = DropQuad { rect: [100.0, 200.0, 110.0, 215.0], alpha: 128 };
        let v = drop_vertices(&q, [0.0, 0.0, 640.0, 480.0], (640, 480), [0.0, 0.0, 1.0, 1.0]);
        let px = |p: [f32; 2]| [((p[0] + 1.0) * 320.0 * 1000.0).round() / 1000.0, ((1.0 - p[1]) * 240.0 * 1000.0).round() / 1000.0];
        assert_eq!(px(v[0].pos), [102.5, 200.0]);
        assert_eq!(px(v[1].pos), [100.0, 215.0]);
        assert_eq!(px(v[2].pos), [110.0, 215.0]);
        assert_eq!(px(v[3].pos), [107.5, 200.0]);
        // Lookup rows of 0x1C3060 for this drop: (W/128, 0, cx/640) and (0, H/128, cy/480).
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
        assert!(close(v[0].row_u, [10.0 / 128.0, 0.0, 105.0 / 640.0]));
        assert!(close(v[0].row_v, [0.0, 15.0 / 128.0, 207.5 / 480.0]));
        assert!((v[0].alpha - 128.0 / 255.0).abs() < 1e-6);
    }
}
