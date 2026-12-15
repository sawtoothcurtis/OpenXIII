// Improved build: the loading animation drawn by the thread that presents while a load blocks
// the game thread (Renderer::hold_start_painting). UWinLoadingAnimationThreadLauncher (PC,
// Xbox default.xbe 0x1D7F10) is a thread of its own that draws a new frame
// every 75 to 124 ms for the whole LoadMap; the game thread here builds the level meanwhile, so
// that thread draws the frames itself, from the same tiles, materials and filters as the Canvas
// (set_hud, prepare_canvas): no frame is shown twice in a turn.

/// Canvas tiles in screen pixels, texture × colour (D3DTOP_MODULATE of TEXTURE and DIFFUSE, colour
/// and alpha), the canvas's alpha test (GREATER than the reference), and the bicubic read of
/// enlarged text (d3d.rs sample_fine), as the main shader draws them.
const PAINT_SHADER: &str = r#"
struct HudU { screen: vec4<f32> };
@group(0) @binding(0) var<uniform> hu: HudU;
@group(1) @binding(0) var t0: texture_2d<f32>;
@group(1) @binding(1) var s0: sampler;

struct POut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) mode: vec2<f32>,
};

@vertex
fn vs_main(@location(0) p: vec2<f32>, @location(1) uv: vec2<f32>, @location(2) c: vec4<f32>, @location(3) m: vec2<f32>) -> POut {
    var o: POut;
    o.pos = vec4<f32>(p.x / hu.screen.x * 2.0 - 1.0, 1.0 - p.y / hu.screen.y * 2.0, 0.0, 1.0);
    o.uv = uv;
    o.color = c;
    o.mode = m;
    return o;
}

fn sample_fine(uv: vec2<f32>) -> vec4<f32> {
    let dims0 = vec2<f32>(textureDimensions(t0, 0));
    let dx = dpdx(uv * dims0);
    let dy = dpdy(uv * dims0);
    let rho = max(length(dx), length(dy));
    let last = f32(textureNumLevels(t0) - 1u);
    let lvl = clamp(floor(log2(max(rho, 1.0))), 0.0, last);
    let dims = vec2<f32>(textureDimensions(t0, u32(lvl)));
    let p = uv * dims - 0.5;
    let base = floor(p);
    let f = p - base;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let c0 = (base - 0.5) / dims;
    let c3 = (base + 2.5) / dims;
    let c12 = (base + 0.5 + w2 / w12) / dims;
    var r = textureSampleLevel(t0, s0, vec2<f32>(c0.x, c0.y), lvl) * w0.x * w0.y;
    r += textureSampleLevel(t0, s0, vec2<f32>(c12.x, c0.y), lvl) * w12.x * w0.y;
    r += textureSampleLevel(t0, s0, vec2<f32>(c3.x, c0.y), lvl) * w3.x * w0.y;
    r += textureSampleLevel(t0, s0, vec2<f32>(c0.x, c12.y), lvl) * w0.x * w12.y;
    r += textureSampleLevel(t0, s0, vec2<f32>(c12.x, c12.y), lvl) * w12.x * w12.y;
    r += textureSampleLevel(t0, s0, vec2<f32>(c3.x, c12.y), lvl) * w3.x * w12.y;
    r += textureSampleLevel(t0, s0, vec2<f32>(c0.x, c3.y), lvl) * w0.x * w3.y;
    r += textureSampleLevel(t0, s0, vec2<f32>(c12.x, c3.y), lvl) * w12.x * w3.y;
    r += textureSampleLevel(t0, s0, vec2<f32>(c3.x, c3.y), lvl) * w3.x * w3.y;
    return clamp(r, vec4<f32>(0.0), vec4<f32>(1.0));
}

@fragment
fn fs_main(i: POut) -> @location(0) vec4<f32> {
    let plain = textureSample(t0, s0, i.uv);
    let fine = sample_fine(i.uv);
    var t = plain;
    if (i.mode.x > 0.5) { t = fine; }
    let cur = clamp(t * i.color, vec4<f32>(0.0), vec4<f32>(1.0));
    if (i.mode.y >= 0.0 && !(floor(cur.a * 255.0 + 0.5) > i.mode.y)) {
        discard;
    }
    return cur;
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PaintVertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
    /// x: bicubic read (1) or not (0); y: alpha test reference, −1 without.
    mode: [f32; 2],
}

/// What a tile is drawn with: material key, POINT, font letter, enlarged.
type PaintKey = (Arc<str>, bool, bool, bool);

struct PaintGroup {
    key: PaintKey,
    group: wgpu::BindGroup,
    /// Index in `LoadingPainter::pipelines`.
    pipeline: usize,
    mode: [f32; 2],
}

/// The loading animation's frames drawn without the VM or the Renderer: its state, the bind
/// groups of its materials, a pipeline per blending.
pub struct LoadingPainter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pub paint: openxiii_vm::loading_anim::LoadingPaint,
    pipelines: Vec<wgpu::RenderPipeline>,
    groups: Vec<PaintGroup>,
    uniform: wgpu::BindGroup,
}

fn paint_key(d: &openxiii_vm::canvas::HudDraw) -> Option<PaintKey> {
    match d {
        openxiii_vm::canvas::HudDraw::Tile { material, point, glyph, enlarged, .. } => Some((material.clone(), *point, *glyph, *enlarged)),
        _ => None,
    }
}

impl LoadingPainter {
    /// Clears `target` to black (FRenderInterface::Clear) and draws `tiles` over it.
    pub fn draw(&self, tiles: &[openxiii_vm::canvas::HudDraw], target: &wgpu::TextureView) {
        let mut vertices: Vec<PaintVertex> = Vec::new();
        let mut batches: Vec<(usize, u32, u32)> = Vec::new();
        for d in tiles {
            let openxiii_vm::canvas::HudDraw::Tile { x1, y1, x2, y2, uv, color, .. } = d else { continue };
            let Some(key) = paint_key(d) else { continue };
            let Some(gi) = self.groups.iter().position(|g| g.key == key) else { continue };
            let mode = self.groups[gi].mode;
            // FColor (B, G, R, A) as the vertex's diffuse (R, G, B, A).
            let c = [color[2] as f32 / 255.0, color[1] as f32 / 255.0, color[0] as f32 / 255.0, color[3] as f32 / 255.0];
            let v = |x: f32, y: f32, u: f32, w: f32| PaintVertex { position: [x, y], uv: [u, w], color: c, mode };
            let first = vertices.len() as u32;
            // set_hud's triangles: (x1, y1)-(x2, y1)-(x2, y2) and (x1, y1)-(x2, y2)-(x1, y2).
            vertices.extend([
                v(*x1, *y1, uv[0], uv[1]),
                v(*x2, *y1, uv[2], uv[1]),
                v(*x2, *y2, uv[2], uv[3]),
                v(*x1, *y1, uv[0], uv[1]),
                v(*x2, *y2, uv[2], uv[3]),
                v(*x1, *y2, uv[0], uv[3]),
            ]);
            match batches.last_mut() {
                Some((g, _, n)) if *g == gi => *n += 6,
                _ => batches.push((gi, first, 6)),
            }
        }
        let buffer = (!vertices.is_empty()).then(|| {
            self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("loading animation"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("loading animation") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("loading animation"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let Some(buffer) = &buffer {
                pass.set_bind_group(0, &self.uniform, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                for (gi, first, count) in batches {
                    let g = &self.groups[gi];
                    pass.set_pipeline(&self.pipelines[g.pipeline]);
                    pass.set_bind_group(1, &g.group, &[]);
                    pass.draw(first..first + count, 0..1);
                }
            }
        }
        submit_value(&self.queue, [encoder.finish()]);
    }
}

impl Renderer {
    /// The painter of `paint`'s frames for targets in `format`, the size of the drawn frame. None
    /// when one of its materials is not a single texture × colour pass (the Canvas would draw it
    /// otherwise): the kept frames are then shown again, as before.
    pub fn loading_painter(&mut self, library: &mut Library, paint: openxiii_vm::loading_anim::LoadingPaint, format: wgpu::TextureFormat) -> Result<LoadingPainter, (openxiii_vm::loading_anim::LoadingPaint, String)> {
        use openxiii_assets::material::d3d::{TA_DIFFUSE, TA_TEXTURE, TOP_MODULATE};
        let view = d3d_view(&Camera { position: [0.0; 3], yaw: 0.0, pitch: 0.0, roll: 0.0 });
        let lighting = Lighting { lighting: false, color_vertex: true, lightmap: false, lighting_only: false };
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("loading animation"), source: wgpu::ShaderSource::Wgsl(crate::d3d::for_opengl(PAINT_SHADER.into())) });
        let mut blends: Vec<Option<(u32, u32)>> = Vec::new();
        let mut pipelines = Vec::new();
        let mut groups: Vec<PaintGroup> = Vec::new();
        for d in paint.templates() {
            let Some(key) = paint_key(&d) else { continue };
            if groups.iter().any(|g| g.key == key) {
                continue;
            }
            let (material, point, glyph, enlarged) = key.clone();
            let result = self.materials.set_material(library, (!material.is_empty()).then_some(&*material), lighting, self.frame, view);
            let refuse = |why: String| Err((paint.clone(), format!("{material}: {why}")));
            if let Some(e) = &result.error {
                return refuse(e.clone());
            }
            let [pass] = result.passes.as_slice() else { return refuse(format!("{} passes", result.passes.len())) };
            let st = &pass.stages[0];
            let modulate = |op: u32, a: u32, b: u32| op == TOP_MODULATE && ((a, b) == (TA_TEXTURE, TA_DIFFUSE) || (a, b) == (TA_DIFFUSE, TA_TEXTURE));
            let path = match &st.texture {
                Some(TexRef::Bitmap(p)) if pass.stages_used == 1 && modulate(st.color_op, st.color_arg1, st.color_arg2) && modulate(st.alpha_op, st.alpha_arg1, st.alpha_arg2) => p.clone(),
                _ => return refuse(format!("stages {} ops {}/{} args {}/{} {}/{}", pass.stages_used, st.color_op, st.alpha_op, st.color_arg1, st.color_arg2, st.alpha_arg1, st.alpha_arg2)),
            };
            let Some(texture) = self.texture(library, group_texture(&path)) else { return refuse("unreadable texture".into()) };
            // prepare_canvas: enlarged text read with the bicubic filter, POINT otherwise kept.
            let text_bicubic = sample_enlarged_text(point, glyph, enlarged, self.session_graphics);
            let fine = text_bicubic || (!point && openxiii_assets::mod_textures::is_fine(&path));
            let mode = if (point && !text_bicubic) || st.point_filter { SAMPLER_POINT } else { SAMPLER_SCREEN };
            let sampler = self.sampler_for(st.address[0], st.address[1], mode).clone();
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("loading animation"),
                layout: &self.hud.pipeline.get_bind_group_layout(1),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&texture) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                ],
            });
            let blend = pass.alpha_blending.then_some((pass.src_blend, pass.dest_blend));
            let pipeline = match blends.iter().position(|b| *b == blend) {
                Some(i) => i,
                None => {
                    blends.push(blend);
                    pipelines.push(self.paint_pipeline(&shader, format, blend));
                    pipelines.len() - 1
                }
            };
            let alpha_ref = if pass.alpha_test { pass.alpha_ref as f32 } else { -1.0 };
            groups.push(PaintGroup { key, group, pipeline, mode: [if fine { 1.0 } else { 0.0 }, alpha_ref] });
        }
        let uniform_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("loading animation"),
            contents: bytemuck::cast_slice(&[self.width as f32, self.height as f32, 0.0, 0.0]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let uniform = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("loading animation"),
            layout: &self.hud.pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform_buffer.as_entire_binding() }],
        });
        Ok(LoadingPainter { device: self.device.clone(), queue: self.queue.clone(), paint, pipelines, groups, uniform })
    }

    fn paint_pipeline(&self, shader: &wgpu::ShaderModule, format: wgpu::TextureFormat, blend: Option<(u32, u32)>) -> wgpu::RenderPipeline {
        self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("loading animation"),
            layout: Some(&self.hud.layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<PaintVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x2],
                })],
            },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                // D3D8 blends colour and alpha with the same factors (d3d::blend_state).
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: blend.map(|(s, d)| {
                        let c = wgpu::BlendComponent { src_factor: d3d::factor(s), dst_factor: d3d::factor(d), operation: wgpu::BlendOperation::Add };
                        wgpu::BlendState { color: c, alpha: c }
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    /// The painted hold needs the device from another thread: not on OpenGL, whose context stays
    /// current on the game thread (WGL refuses it elsewhere, ERROR_BUSY). There the load shows
    /// its last frame, as `hold_start` does.
    pub fn painting_hold_possible(&self) -> bool {
        !OPENGL_DEVICE.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Improved build: during a blocking load, the loading animation goes on, drawn by the thread
    /// that holds the surface (`hold_start`'s, a present about every 16 ms for screens with a
    /// variable refresh rate): its next frame at `next` (after its 75 to 124 ms pause), then each
    /// later one after its own pause, as UWinLoadingAnimationThreadLauncher's thread. `shown`: the
    /// frame on screen until then. The gamma ramp and the frame's box (Linux) as on the game
    /// thread's frames. `hold_stop` gives the animation back. Err(painter) without a surface.
    pub fn hold_start_painting(&mut self, mut painter: LoadingPainter, shown: Vec<openxiii_vm::canvas::HudDraw>, next: std::time::Instant) -> Result<Option<PresentHold>, LoadingPainter> {
        if !self.painting_hold_possible() {
            return Err(painter);
        }
        let Some((surface, config)) = self.surface.take() else { return Err(painter) };
        let gamma = self.gamma.map(crate::gamma::ramp).filter(|r| !crate::gamma::is_identity(r));
        let gamma_renderer = self.gamma_renderer.take();
        let frame_box = std::mem::take(&mut self.frame_box);
        let (device, queue) = (self.device.clone(), self.queue.clone());
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_thread = stop.clone();
        let present_after_finish = self.present_after_finish;
        let thread = std::thread::Builder::new().name("present hold".into()).spawn(move || {
            let mut frame_box = frame_box;
            let mut gamma_renderer = gamma_renderer;
            let mut longest = std::time::Duration::ZERO;
            let started = std::time::Instant::now();
            let mut longest_end = started;
            let mut last = started;
            let mut presents = 0u32;
            let mut tiles = shown;
            let mut next = next;
            let mut frames = 0u32;
            while !stop_thread.load(std::sync::atomic::Ordering::Acquire) {
                std::thread::sleep(std::time::Duration::from_millis(5));
                if stop_thread.load(std::sync::atomic::Ordering::Acquire) {
                    break;
                }
                // RenderAnimation, then Sleep(rand() % 50 + 75).
                let now = std::time::Instant::now();
                let new_frame = now >= next;
                if new_frame {
                    tiles = painter.paint.next_frame();
                    next = now + std::time::Duration::from_millis(painter.paint.anim.pause_ms());
                    frames += 1;
                }
                if !new_frame && last.elapsed() < std::time::Duration::from_millis(16) {
                    continue;
                }
                let frame = match surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
                    _ => continue,
                };
                let target = frame_box.texture.clone().unwrap_or_else(|| frame.texture.clone());
                painter.draw(&tiles, &target.create_view(&wgpu::TextureViewDescriptor::default()));
                if let Some(ramp) = gamma.as_ref().filter(|_| target.usage().contains(wgpu::TextureUsages::COPY_SRC)) {
                    let g = gamma_renderer.get_or_insert_with(|| crate::gamma::GammaRenderer::new(&device, target.format()));
                    g.apply(&device, &queue, &target, ramp);
                }
                if let Some(boxed) = frame_box.texture.clone() {
                    let rect = frame_box.rect();
                    let format = frame.texture.format();
                    let scaler = frame_box.scaler.get_or_insert_with(|| crate::frame_scale::FrameScaler::new(&device, format));
                    scaler.draw(&device, &queue, &boxed, &frame.texture, rect);
                }
                if present_after_finish {
                    let _ = device.poll(wgpu::PollType::wait_indefinitely());
                }
                queue.present(frame);
                presents += 1;
                if last.elapsed() > longest {
                    longest = last.elapsed();
                    longest_end = std::time::Instant::now();
                }
                last = std::time::Instant::now();
            }
            diag(&format!("load: {frames} new loading animation frames drawn during the hold"));
            HoldEnd { surface, config, presents, longest, longest_end, painted: Some((painter.paint.anim, frame_box, gamma_renderer)) }
        });
        Ok(thread.ok().map(|thread| PresentHold { stop, thread }))
    }
}
