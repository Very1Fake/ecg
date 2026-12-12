use common::{
    block::Block,
    coord::{CHUNK_SQUARE, ChunkId},
};
use common_log::{prof, span};
use wgpu::BufferUsages;
#[cfg(feature = "debug_overlay")]
use winit::keyboard::ModifiersKeyState;
use winit::{
    event::{ElementState, WindowEvent},
    keyboard::KeyCode,
};

#[cfg(feature = "debug_overlay")]
use crate::scene::egui::DebugOverlay;
use crate::{
    SharedGameState,
    render::{
        buffer::{Buffer, DynamicBuffer},
        pipelines::{GlobalModel, Globals, GlobalsBindGroup},
        primitives::{
            instance::{Instance, RawInstance},
            vertex::Vertex,
        },
        renderer::drawer::{Drawer, borrow_renderer},
    },
    scene::chunk::LogicChunk,
    types::{F32x3, Rotation},
    window::{
        Window,
        event::{Event, Input},
    },
};

use self::{
    camera::{Camera, CameraController, CameraMode},
    chunk::ChunkManager,
    figure::voxel::Voxel,
};

pub mod camera;
pub mod chunk;
pub mod figure;

#[cfg(feature = "debug_overlay")]
pub mod egui;

// FIX: Make implement PlayState to handle events
/// Represents a world scene state
pub struct Scene {
    // Render
    pub model: GlobalModel,
    pub globals_bind_group: GlobalsBindGroup,

    // Camera
    pub camera: Camera,
    pub camera_controller: CameraController,

    // World
    pub chunk_manager: ChunkManager,

    // Objects
    pub pyramid_vertices: Buffer<Vertex>,
    pub pyramid_indices: Buffer<u16>,
    pub voxel: Voxel,
    pub voxel_instance: Instance,
    pub voxel_instance_buffer: DynamicBuffer<RawInstance>,

    // UI
    force_cursor_grub: bool,

    #[cfg(feature = "debug_overlay")]
    pub overlay: DebugOverlay,
}

impl Scene {
    /// Create new `Scene`
    pub fn new(window: &mut Window) -> Self {
        span!(_guard, "new", "Scene::new");
        window.grab_cursor(true);
        let renderer = window.renderer_mut();

        let resolution = renderer.resolution();

        let model = GlobalModel {
            globals: renderer.create_consts(&[Globals::default()]),
        };

        let globals_bind_group = renderer.bind_globals(&model);

        let voxel_instance = Instance::new(F32x3::ZERO, Rotation::IDENTITY);
        let voxel_instance_buffer = DynamicBuffer::new(&renderer.device, 1, BufferUsages::VERTEX);
        voxel_instance_buffer.update(&renderer.queue, &[voxel_instance.as_raw()], 0);

        let mut chunk_manager = ChunkManager::new();

        chunk_manager.logic.insert(ChunkId::ZERO, {
            let mut chunk = LogicChunk::new();
            chunk
                .blocks_mut()
                .iter_mut()
                .skip(CHUNK_SQUARE * 8)
                .zip(Block::ALL.iter())
                .for_each(|(block, block_type)| *block = *block_type);
            chunk
        });

        Self {
            model,
            globals_bind_group,

            camera: Camera::new(
                resolution.x as f32 / resolution.y as f32,
                CameraMode::FirstPerson,
            ),
            camera_controller: CameraController::default(),

            chunk_manager,

            pyramid_vertices: Buffer::new(&renderer.device, Vertex::PYRAMID, BufferUsages::VERTEX),
            pyramid_indices: Buffer::new(&renderer.device, Vertex::INDICES, BufferUsages::INDEX),

            voxel: Voxel::new(&renderer.device),
            voxel_instance,
            voxel_instance_buffer,

            force_cursor_grub: true,

            #[cfg(feature = "debug_overlay")]
            overlay: DebugOverlay::new(window.inner.clone()),
        }
    }

    fn toggle_cursor_grub(&mut self) {
        self.force_cursor_grub = !self.force_cursor_grub;
        self.camera_controller.reset();
    }

    /// Forwards [`WindowEvent`] to an overlay. NO-OP if debug overlay is not compiled.
    #[inline(always)]
    pub fn forward_window_event(&mut self, _event: &WindowEvent, _cursor_grabbed: bool) -> bool {
        #[cfg(feature = "debug_overlay")]
        if self.overlay.show {
            self.overlay.handle_event(_event, _cursor_grabbed)
        } else {
            false
        }
        #[cfg(not(feature = "debug_overlay"))]
        return false;
    }

    /// Processes [`Event`]. Returns `true` if game should quit
    pub fn handle_event(&mut self, event: Event) -> bool {
        match event {
            Event::Resize(size) => self.camera.aspect = size.x as f32 / size.y as f32,
            // FIX: Abnormal touchpad sensitivity
            Event::MouseMove(delta, true) => self.camera.rotate(delta),
            Event::Zoom(delta, true) => self.camera.zoom(delta),
            Event::Key(Input::Key(key), state, modifiers) => {
                match key {
                    KeyCode::Escape => return true,
                    KeyCode::KeyP if matches!(state, ElementState::Released) => {
                        self.toggle_cursor_grub()
                    }
                    #[cfg(feature = "debug_overlay")]
                    KeyCode::F3
                        if matches!(state, ElementState::Released)
                            && matches!(modifiers.lshift_state(), ModifiersKeyState::Pressed) =>
                    {
                        self.overlay.toggle_top_bar();
                    }
                    #[cfg(feature = "debug_overlay")]
                    KeyCode::F3 if matches!(state, ElementState::Released) => {
                        self.overlay.show = !self.overlay.show
                    }
                    _ => {}
                }

                if self.force_cursor_grub {
                    self.camera_controller.virtual_key(key, state);
                }
            }
            Event::Focused(focused) => self.force_cursor_grub = focused,
            _ => {}
        }

        false
    }

    // TODO: Decouple ticking and drawing into separate threads
    /// Update scene state.
    pub fn tick(&mut self, window: &mut Window, game: &SharedGameState) {
        span!(_guard, "tick", "Scene::tick");

        // Update camera
        let tick_dur = game.clock.duration();
        self.camera.update(tick_dur);
        self.camera_controller
            .move_camera(&mut self.camera, tick_dur);
        window.renderer().update_consts(
            &self.model.globals,
            &[Globals::new(self.camera.proj_mat(), self.camera.view_mat())],
        );

        self.chunk_manager
            .maintain(&window.renderer().device, &game.runtime, &self.camera);

        // Update voxel position
        if matches!(self.camera.mode, CameraMode::ThirdPerson) {
            self.voxel_instance.position = self.camera.pos;
            window.renderer().update_dynamic_buffer(
                &self.voxel_instance_buffer,
                &[self.voxel_instance.as_raw()],
            );
        }

        window.grab_cursor(self.force_cursor_grub);
    }

    /// Draw in-game objects
    pub fn draw(&mut self, game: &mut SharedGameState, window: &mut Window) {
        let renderer = window.renderer_mut();
        let (surface, encoder) = match renderer.start_frame() {
            Ok(Some(ret)) => ret,
            // Skip frame
            Ok(None) => return,
            Err(err) => panic!("Unrecoverable render error when starting a new frame: {err:#?}"),
        };
        let info = &renderer.info;
        let borrow = borrow_renderer!(renderer);
        let mut drawer = Drawer::new(borrow, encoder, surface, &self.globals_bind_group);

        {
            prof!(_guard, "Render::FirstPass");
            let mut pass = drawer.first_pass();
            // Draw "terrain"
            {
                // Test pyramid
                pass.draw_pyramid(&self.pyramid_vertices, &self.pyramid_indices);

                let mut drawer = pass.terrain_drawer();

                // Draw chunks
                self.chunk_manager
                    .terrain
                    .values()
                    .for_each(|chunk| drawer.draw(chunk));
            }

            // Draw figures
            pass.draw_figure(&self.voxel, &self.voxel_instance_buffer);
        }

        #[cfg(feature = "debug_overlay")]
        if self.overlay.show {
            use crate::scene::egui::DebugPayload;

            prof!(_guard, "Render::DebugOverlayPass");
            drawer.draw_overlay(self.overlay.draw(DebugPayload {
                game,
                camera: &mut self.camera,
                chunk_manager: &mut self.chunk_manager,
                renderer: info,
            }));
        }
    }
}
