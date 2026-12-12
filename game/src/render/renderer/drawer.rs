use std::iter::once;

#[cfg(feature = "debug_overlay")]
use wgpu::SurfaceConfiguration;
use wgpu::{
    Color, CommandEncoder, Device, IndexFormat, LoadOp, Operations, Queue, RenderPass,
    RenderPassColorAttachment, RenderPassDepthStencilAttachment, RenderPassDescriptor, StoreOp,
    SurfaceTexture, TextureView, TextureViewDescriptor,
};
use wgpu_profiler::{GpuProfiler, OwningScope, Scope};

use crate::render::buffer::{Buffer, DynamicBuffer};
use crate::render::pipelines::GlobalsBindGroup;
#[cfg(feature = "debug_overlay")]
use crate::scene::egui::OverlayOutput;

use crate::render::primitives::instance::RawInstance;
use crate::render::texture::Texture;
use crate::render::{model::Model, primitives::vertex::Vertex};
use crate::scene::chunk::TerrainChunk;

use super::pipelines::Pipelines;

#[cfg(feature = "debug_overlay")]
use egui_wgpu::ScreenDescriptor;

pub struct RendererBorrow<'frame> {
    pub device: &'frame Device,
    pub queue: &'frame Queue,
    pub pipelines: &'frame Pipelines,
    pub depth_texture: &'frame Texture,
    pub profiler: &'frame mut GpuProfiler,
    #[cfg(feature = "debug_overlay")]
    pub egui: &'frame mut egui_wgpu::Renderer,
    #[cfg(feature = "debug_overlay")]
    pub config: &'frame SurfaceConfiguration,
}

macro_rules! borrow_renderer {
    ($renderer:expr) => {
        crate::render::renderer::drawer::RendererBorrow {
            device: &$renderer.device,
            queue: &$renderer.queue,
            pipelines: &$renderer.pipelines,
            depth_texture: &$renderer.depth_texture,
            profiler: &mut $renderer.profiler,
            #[cfg(feature = "debug_overlay")]
            egui: &mut $renderer.egui,
            #[cfg(feature = "debug_overlay")]
            config: &$renderer.config,
        }
    };
}

pub(crate) use borrow_renderer;

/// Used to draw on current frame.
///
/// Draw calls will be submitted when the object is dropped.
pub struct Drawer<'frame> {
    encoder: Option<CommandEncoder>,
    renderer: RendererBorrow<'frame>,
    output_texture: Option<SurfaceTexture>,
    output_view: TextureView,
    globals: &'frame GlobalsBindGroup,
}

impl<'frame> Drawer<'frame> {
    pub fn new(
        renderer: RendererBorrow<'frame>,
        encoder: CommandEncoder,
        surface: SurfaceTexture,
        globals: &'frame GlobalsBindGroup,
    ) -> Self {
        let output_view = surface
            .texture
            .create_view(&TextureViewDescriptor::default());

        Self {
            encoder: Some(encoder),
            renderer,
            output_texture: Some(surface),
            output_view,
            globals,
        }
    }

    /// Returns sub drawer for the first pass
    pub fn first_pass<'a>(&'a mut self) -> FirstPassDrawer<'a> {
        let encoder = self.encoder.as_mut().unwrap();
        let mut render_pass = self.renderer.profiler.owning_scope(
            "FirstPass",
            encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("FirstPass"),
                // Where to we draw colors
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &self.output_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        // Where to pick the previous frame.
                        // Clears screen with specified color
                        // NOTE: Right now used as simple skybox
                        load: LoadOp::Clear(Color {
                            r: 0.458,
                            g: 0.909,
                            b: 1.0,
                            a: 1.0,
                        }),
                        // Write results to texture
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &self.renderer.depth_texture.view,
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.0),
                        store: StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            }),
        );

        render_pass.set_bind_group(0, &self.globals.inner, &[]);

        FirstPassDrawer {
            render_pass,
            pipelines: self.renderer.pipelines,
        }
    }

    // FIX: Handle egui textures better
    /// Draw debug overlay
    #[cfg(feature = "debug_overlay")]
    pub fn draw_overlay(
        &mut self,
        OverlayOutput {
            mesh,
            mut textures_delta,
            pixels_per_point,
        }: OverlayOutput,
    ) {
        common_log::prof!(_guard, "Drawer::draw_overlay");
        // Finalize frame
        // FIX: Fixes cursor flickering, but cursor icons won't change
        let encoder = self.encoder.as_mut().unwrap();
        let screen_descriptor = &ScreenDescriptor {
            size_in_pixels: [self.renderer.config.width, self.renderer.config.height],
            pixels_per_point,
        };

        // Apply delta
        for (id, deltas) in textures_delta.set.drain() {
            for delta in deltas {
                self.renderer.egui.update_texture(
                    &self.renderer.device,
                    &self.renderer.queue,
                    id,
                    &delta,
                );
            }
        }
        for id in textures_delta.free.drain() {
            self.renderer.egui.free_texture(&id);
        }

        self.renderer.egui.update_buffers(
            &self.renderer.device,
            &self.renderer.queue,
            encoder,
            &mesh,
            screen_descriptor,
        );

        let pass = encoder.begin_render_pass(&RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.output_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            label: Some("EguiRenderPass"),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        // Record all commands to encoder
        self.renderer
            .egui
            .render(&mut pass.forget_lifetime(), &mesh, screen_descriptor);
    }
}

impl<'frame> Drop for Drawer<'frame> {
    fn drop(&mut self) {
        let mut encoder = self.encoder.take().unwrap();
        self.renderer.profiler.resolve_queries(&mut encoder);

        // Submit render operations
        self.renderer.queue.submit(once(encoder.finish()));

        // Show rendered frame
        self.renderer
            .queue
            .present(self.output_texture.take().unwrap());

        self.renderer
            .profiler
            .end_frame()
            .expect("GPU Profiler error!");
    }
}

// TODO: Add render texture to renderer and use it here (for upscale/downscale)
/// Sub drawer that handles first render pass (terrain, figures)
#[must_use]
pub struct FirstPassDrawer<'pass> {
    render_pass: OwningScope<'pass, RenderPass<'pass>>,
    pipelines: &'pass Pipelines,
}

impl<'pass> FirstPassDrawer<'pass> {
    /// Draw debug pyramid
    pub fn draw_pyramid(&mut self, vertices: &'pass Buffer<Vertex>, indices: &'pass Buffer<u16>) {
        let mut render_pass = self.render_pass.scope("pyramid");

        render_pass.set_pipeline(&self.pipelines.terrain.inner);
        render_pass.set_vertex_buffer(0, vertices.buffer.slice(..));
        render_pass.set_index_buffer(indices.buffer.slice(..), IndexFormat::Uint16);
        render_pass.draw_indexed(0..Vertex::INDICES.len() as u32, 0, 0..1);
    }

    /// Returns TerrainDrawer
    pub fn terrain_drawer(&mut self) -> TerrainDrawer<'_, 'pass> {
        let mut render_pass = self.render_pass.scope("terrain");

        render_pass.set_pipeline(&self.pipelines.terrain.inner);

        TerrainDrawer { render_pass }
    }

    // FIX: Make `FiguresDrawer` sub drawer for this operation
    pub fn draw_figure<T: Model>(
        &mut self,
        model: &'pass T,
        instances: &'pass DynamicBuffer<RawInstance>,
    ) {
        let mut render_pass = self.render_pass.scope("figure");

        let (index_buffer, count) = model.get_indices();

        render_pass.set_pipeline(&self.pipelines.figure.inner);
        render_pass.set_vertex_buffer(0, model.get_vertices().slice(..));
        render_pass.set_vertex_buffer(1, instances.buffer.slice(..));
        render_pass.set_index_buffer(index_buffer.slice(..), IndexFormat::Uint16);
        // TODO: Make safe cast
        render_pass.draw_indexed(0..count, 0, 0..instances.length() as u32);
    }
}

#[must_use]
pub struct TerrainDrawer<'pass_ref, 'pass: 'pass_ref> {
    render_pass: Scope<'pass_ref, RenderPass<'pass>>,
}

impl<'pass_ref, 'pass: 'pass_ref> TerrainDrawer<'pass_ref, 'pass> {
    /// Draw terrain chunk
    pub fn draw(&mut self, chunk: &'pass TerrainChunk) {
        self.render_pass
            .set_vertex_buffer(0, chunk.vertex_buffer.buffer.slice(..));
        self.render_pass
            .set_index_buffer(chunk.index_buffer.buffer.slice(..), IndexFormat::Uint32);
        self.render_pass
            .draw_indexed(0..chunk.index_buffer.length() as u32, 0, 0..1);
    }
}
