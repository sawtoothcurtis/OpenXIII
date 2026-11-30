#![cfg_attr(not(target_os = "linux"), allow(dead_code))]
//! Linux: a frame drawn at its own size shown scaled in a rectangle of the window, black around
//! it (Renderer::set_frame_box), as a screen shows a smaller video mode on a wider panel.

const SHADER: &str = r#"
@group(0) @binding(0) var frame: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
struct Out { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs_main(@builtin(vertex_index) i: u32) -> Out {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: Out;
    out.position = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    return out;
}
@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> {
    return textureSample(frame, linear_sampler, input.uv);
}
"#;

pub struct FrameScaler {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

impl FrameScaler {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame scale"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("frame scale"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("frame scale"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("frame scale"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("frame scale"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        FrameScaler { pipeline, layout, sampler }
    }

    /// `frame` into `window`: black everywhere, the frame scaled into `rect` (x, y, width, height).
    pub fn draw(&self, device: &wgpu::Device, queue: &wgpu::Queue, frame: &wgpu::Texture, window: &wgpu::Texture, rect: (u32, u32, u32, u32)) {
        let source = frame.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame scale"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&source) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        let target = window.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame scale") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame scale"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let (x, y, w, h) = rect;
            pass.set_viewport(x as f32, y as f32, w as f32, h as f32, 0.0, 1.0);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([encoder.finish()]);
    }
}

/// The rectangle a `frame`-sized picture takes in a `window`: as large as the window allows with
/// the frame's shape, centred (bars on the sides for a narrower shape, above and below for a
/// wider one), as a screen shows a video mode of another shape with its proportions kept.
pub fn fit(frame: (u32, u32), window: (u32, u32)) -> (u32, u32, u32, u32) {
    let (fw, fh) = (frame.0.max(1) as u64, frame.1.max(1) as u64);
    let (ww, wh) = (window.0 as u64, window.1 as u64);
    let (w, h) = if ww * fh >= wh * fw { (wh * fw / fh, wh) } else { (ww, ww * fh / fw) };
    (((ww - w) / 2) as u32, ((wh - h) / 2) as u32, w as u32, h as u32)
}

#[cfg(test)]
mod tests {
    /// A 4:3 frame on a 16:9 window: the window's height, 4:3 wide, centred; a 16:9 frame on a
    /// 16:10 window: the window's width, bars above and below; the same shape: the whole window.
    #[test]
    fn box_in_the_window() {
        assert_eq!(super::fit((1024, 768), (1920, 1080)), (240, 0, 1440, 1080));
        assert_eq!(super::fit((1024, 768), (2560, 1080)), (560, 0, 1440, 1080));
        assert_eq!(super::fit((1024, 768), (1600, 1200)), (0, 0, 1600, 1200));
        assert_eq!(super::fit((1024, 768), (1280, 1024)), (0, 32, 1280, 960));
        assert_eq!(super::fit((1280, 720), (1920, 1200)), (0, 60, 1920, 1080));
        assert_eq!(super::fit((1280, 800), (1920, 1200)), (0, 0, 1920, 1200));
    }
}
