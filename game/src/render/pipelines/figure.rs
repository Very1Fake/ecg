use common_log::span;
use wgpu::{
    BindGroupLayoutEntry, BindingType, BlendState, BufferBindingType, ColorTargetState,
    ColorWrites, CompareFunction, DepthBiasState, DepthStencilState, Device, Face, FragmentState,
    FrontFace, MultisampleState, PipelineCompilationOptions, PipelineLayoutDescriptor, PolygonMode,
    PrimitiveState, PrimitiveTopology, RenderPipeline, RenderPipelineDescriptor, ShaderModule,
    ShaderStages, StencilState, SurfaceConfiguration, VertexState,
};

use crate::render::{
    primitives::{instance::RawInstance, vertex::Vertex},
    texture::Texture,
};

use super::GlobalLayout;

pub struct FigurePipeline {
    pub inner: RenderPipeline,
}

impl FigurePipeline {
    pub const LAYOUT: BindGroupLayoutEntry = BindGroupLayoutEntry {
        binding: 0,
        visibility: ShaderStages::VERTEX,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };

    pub fn new(
        device: &Device,
        config: &SurfaceConfiguration,
        shader: &ShaderModule,
        globals_layout: &GlobalLayout,
    ) -> Self {
        span!(_guard, "FigurePipeline::new");

        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("PipelineLayout: Figure"),
            bind_group_layouts: &[Some(&globals_layout.globals)],
            immediate_size: 0,
        });

        Self {
            inner: device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some("RenderPipeline: Figure"),
                layout: Some(&layout),
                // Vertex shader entry point
                vertex: VertexState {
                    module: shader,
                    entry_point: Some("vs_main"),
                    compilation_options: PipelineCompilationOptions::default(),
                    buffers: &[Some(Vertex::LAYOUT), Some(RawInstance::LAYOUT)],
                },
                // Properties of pipeline at primitives assembly and rasterization
                primitive: PrimitiveState {
                    // Use vertices as triangles
                    topology: PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: FrontFace::Cw,
                    cull_mode: Some(Face::Back),
                    unclipped_depth: false,
                    // Used for example to draw wireframes
                    // Requires `NON_FILL_POLYGON_MODE` feature from GPU device
                    polygon_mode: PolygonMode::Fill,
                    conservative: false,
                },
                // No depth yet
                depth_stencil: Some(DepthStencilState {
                    format: Texture::DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(CompareFunction::Less),
                    stencil: StencilState::default(),
                    bias: DepthBiasState::default(),
                }),
                multisample: MultisampleState {
                    // 1 to disable MSAA
                    count: 1,
                    mask: !0,
                    // Something about anti-aliasing
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(FragmentState {
                    module: shader,
                    entry_point: Some("fs_main"),
                    compilation_options: PipelineCompilationOptions::default(),
                    // Color output formats. Just set to surface format
                    targets: &[Some(ColorTargetState {
                        format: config.format,
                        blend: Some(BlendState::REPLACE),
                        write_mask: ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            }),
        }
    }
}
