// The ghost preview is drawn once the world is: a pass of its own over the frame (a mixin on
// `horizon_mod_render::render::world_drawn`, so it sees that module's `WorldDrawn` and its wgpu).
//
// Adapted from Blazematica's overlay pass (MIT; keksi2k, TheApple05, selfmonoraque5): the same
// vertex layout, shader and depth handling, cut down to coloured quads from one list. The data
// is `effortless_building::preview::SCENE`, the GPU objects are kept in `preview::GPU` (the mod's
// crate has no wgpu, so it holds them as `Any`). The world's depth (`render_needs`) hides the
// ghosts behind terrain; a depth buffer of the pass's own keeps their far faces from showing.
fn effortless_building_world_drawn(world: &mut WorldDrawn<'_>) {
    const SHADER: &str = r#"
struct U { clip: mat4x4<f32>, params: vec4<f32>, offset: vec4<f32> };
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
// Read as an unfilterable float texture: `textureLoad` from a `texture_depth_2d` has no GLSL
// translation, so the OpenGL backend refuses the pipeline.
@group(0) @binding(3) var world_depth: texture_2d<f32>;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex fn vs(@location(0) p: vec3<f32>, @location(1) uv: vec2<f32>, @location(2) layer: u32,
              @location(3) color: vec4<f32>, @location(4) light: u32,
              @location(5) normal: vec4<f32>) -> Out {
    var o: Out;
    o.pos = u.clip * vec4<f32>(p, 1.0);
    o.uv = uv;
    o.color = color;
    return o;
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    // Reversed depth: 1 is near, 0 the sky. Behind the world's surface: hidden.
    let dims = vec2<f32>(textureDimensions(world_depth));
    let at = clamp(in.pos.xy * u.params.zw, vec2<f32>(0.0), dims - vec2<f32>(1.0));
    let d = textureLoad(world_depth, vec2<i32>(at), 0).x;
    if in.pos.z < d - 0.000002 { discard; }
    let t = textureSampleLevel(atlas, atlas_sampler, in.uv, 0.0);
    return t * in.color;
}
"#;
    /// Bytes per vertex (`effortless_building::preview::STRIDE`).
    const STRIDE: u64 = 44;

    struct Gpu {
        /// The device everything here was made on: after device recovery the game draws with a
        /// new one.
        device: wgpu::Device,
        format: wgpu::TextureFormat,
        pipeline: wgpu::RenderPipeline,
        layout: wgpu::BindGroupLayout,
        sampler: wgpu::Sampler,
        uniform: wgpu::Buffer,
        white: wgpu::Texture,
        depth: Option<(wgpu::TextureView, [u32; 2])>,
        vertices: Option<(wgpu::Buffer, u32)>,
        indices: Option<(wgpu::Buffer, u32)>,
        revision: u64,
    }

    fn new_gpu(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Gpu {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Effortless Building ghost bindings"),
            entries: &[
                entry(0, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(
                    3,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Effortless Building ghost shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Effortless Building ghost layout"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        // pos, uv, layer, color, light, normal (then glint_uv, unused).
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x2, 2 => Uint32, 3 => Unorm8x4, 4 => Uint32, 5 => Snorm8x4
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Effortless Building ghosts"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: STRIDE,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                })],
            },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Effortless Building sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Effortless Building ghost uniform"),
            size: 96,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let white = wgpu::util::DeviceExt::create_texture_with_data(
            device,
            queue,
            &wgpu::TextureDescriptor {
                label: Some("Effortless Building white"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255, 255, 255, 255],
        );
        Gpu {
            device: device.clone(),
            format,
            pipeline,
            layout,
            sampler,
            uniform,
            white,
            depth: None,
            vertices: None,
            indices: None,
            revision: u64::MAX,
        }
    }

    let scene = effortless_building::preview::SCENE.lock().unwrap_or_else(|e| e.into_inner());
    if scene.quads == 0 {
        return;
    }
    let mut slot = effortless_building::preview::GPU.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = slot.as_ref().and_then(|b| b.downcast_ref::<Gpu>()).is_none_or(|g| g.format != world.color_format || g.device != *world.device);
    if fresh {
        *slot = Some(Box::new(new_gpu(world.device, world.queue, world.color_format)));
    }
    let Some(gpu) = slot.as_mut().and_then(|b| b.downcast_mut::<Gpu>()) else { return };
    if gpu.revision != scene.revision {
        gpu.revision = scene.revision;
        let buffer = wgpu::util::DeviceExt::create_buffer_init(
            world.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("Effortless Building ghost vertices"),
                contents: &scene.bytes,
                usage: wgpu::BufferUsages::VERTEX,
            },
        );
        gpu.vertices = Some((buffer, scene.quads));
        if gpu.indices.as_ref().is_none_or(|(_, n)| *n < scene.quads) {
            let n = scene.quads.next_power_of_two();
            let data: Vec<u32> = (0..n).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| q * 4 + i)).collect();
            let buffer = wgpu::util::DeviceExt::create_buffer_init(
                world.device,
                &wgpu::util::BufferInitDescriptor {
                    label: Some("Effortless Building ghost indices"),
                    contents: bytemuck::cast_slice(&data),
                    usage: wgpu::BufferUsages::INDEX,
                },
            );
            gpu.indices = Some((buffer, n));
        }
    }
    let (Some((vertices, quads)), Some((indices, _))) = (&gpu.vertices, &gpu.indices) else { return };
    let (vertices, indices, quads) = (vertices.clone(), indices.clone(), *quads);
    let anchor = glam::DVec3::new(f64::from(scene.anchor[0]), f64::from(scene.anchor[1]), f64::from(scene.anchor[2]));
    let offset = (anchor - world.camera).as_vec3();
    let clip = world.jittered * glam::Mat4::from_translation(offset);
    let scale = [
        world.depth_size[0] as f32 / world.size[0].max(1) as f32,
        world.depth_size[1] as f32 / world.size[1].max(1) as f32,
    ];
    let mut uniform = [0.0f32; 24];
    uniform[..16].copy_from_slice(&clip.to_cols_array());
    uniform[16..20].copy_from_slice(&[0.0, 0.0, scale[0], scale[1]]);
    uniform[20..23].copy_from_slice(&[offset.x, offset.y, offset.z]);
    world.queue.write_buffer(&gpu.uniform, 0, bytemuck::cast_slice(&uniform));
    let atlas_view = gpu.white.create_view(&Default::default());
    let group = world.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Effortless Building ghost resources"),
        layout: &gpu.layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: gpu.uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&atlas_view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&gpu.sampler) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(world.depth) },
        ],
    });
    let size = world.size;
    if gpu.depth.as_ref().is_none_or(|(_, s)| *s != size) {
        let texture = world.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Effortless Building ghost depth"),
            size: wgpu::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        gpu.depth = Some((texture.create_view(&Default::default()), size));
    }
    let Some((depth, _)) = &gpu.depth else { return };
    let mut pass = world.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("Effortless Building ghosts"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: world.color_view,
            resolve_target: None,
            depth_slice: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth,
            depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
            stencil_ops: None,
        }),
        ..Default::default()
    });
    pass.set_pipeline(&gpu.pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
    pass.set_vertex_buffer(0, vertices.slice(..));
    pass.draw_indexed(0..quads * 6, 0, 0..1);
}
