// TODO: Make crate from this module

use std::sync::Arc;

use common::{
    block::{Block, BlockRepr},
    coord::{CHUNK_CUBE, ChunkId, GlobalCoord},
};
use egui::{
    ClippedPrimitive, Context, DragValue, FontDefinitions, FullOutput, Grid, Panel, RadioButton,
    Slider, TexturesDelta, Ui, Window, global_theme_preference_buttons,
};
use egui_winit::State;
use winit::{
    event::WindowEvent,
    window::{Theme, Window as WinitWindow},
};

use crate::{
    SharedGameState,
    event::InternalEvent,
    render::renderer::RendererInfo,
    scene::{
        camera::{Camera, CameraMode},
        chunk::ChunkManager,
    },
    settings::Settings,
};

// TODO: Make it an independent UI wrapper
/// Handles everything related to debug overlay drawing
pub struct DebugOverlay {
    window: Arc<WinitWindow>,
    ui: State,

    pub show: bool,
    state: DebugOverlayState,
}

impl DebugOverlay {
    pub fn new(window: Arc<WinitWindow>) -> Self {
        let ctx = Context::default();
        ctx.set_fonts(FontDefinitions::default());

        let viewport_id = ctx.viewport_id();
        let ui = State::new(
            ctx,
            viewport_id,
            &window,
            Some(window.scale_factor() as f32),
            Some(Theme::Dark),
            None,
        );

        Self {
            window,
            ui,
            show: false,
            state: DebugOverlayState::new(),
        }
    }

    /// Forwards [`WindowEvent`] to egui. Returns `true`, if event is exclusive
    pub fn handle_event(&mut self, event: &WindowEvent, cursor_grubbed: bool) -> bool {
        match event {
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.ui.on_window_event(&self.window, event).consumed
            }
            WindowEvent::KeyboardInput { .. }
            | WindowEvent::ModifiersChanged(_)
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorEntered { .. }
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::Touch(_)
                if !cursor_grubbed =>
            {
                self.ui.on_window_event(&self.window, event).consumed
            }
            _ => false,
        }
    }

    pub fn toggle_top_bar(&mut self) {
        self.state.top_bar_visible = !self.state.top_bar_visible;
    }

    pub fn draw(&mut self, mut payload: DebugPayload) -> OverlayOutput {
        let input = self.ui.take_egui_input(&self.window);
        let FullOutput {
            platform_output,
            textures_delta,
            shapes,
            pixels_per_point,
            ..
        } = self
            .ui
            .egui_ctx()
            .run_ui(input, self.state.draw(&mut payload));

        self.ui
            .handle_platform_output(&self.window, platform_output);

        // Convert shapes into meshes
        let mesh = self.ui.egui_ctx().tessellate(shapes, pixels_per_point);

        OverlayOutput {
            mesh,
            textures_delta,
            pixels_per_point,
        }
    }
}

////////////////////////////////////////////////////////////////////////////////////////////////////

pub struct DebugPayload<'a> {
    pub game: &'a mut SharedGameState,
    pub camera: &'a mut Camera,
    pub chunk_manager: &'a mut ChunkManager,
    pub renderer: &'a RendererInfo,
}

pub struct OverlayOutput {
    pub mesh: Vec<ClippedPrimitive>,
    pub textures_delta: TexturesDelta,
    pub pixels_per_point: f32,
}

////////////////////////////////////////////////////////////////////////////////////////////////////

/// Represents debug overlay state (windows, buttons, etc.)
pub struct DebugOverlayState {
    // UI Visibility
    /// Overlay top bar
    top_bar_visible: bool,
    /// Graphics tweaks window
    graphics_opened: bool,
    /// GPU timings
    gpu_stats_opened: bool,
    /// Camera tweaks window
    camera_opened: bool,
    /// Chunk tweaks window
    chunks_opened: bool,
    /// Block changer
    painter_opened: bool,
    /// Teleport window
    teleport_opened: bool,

    // Sub states
    graphics_tweaks: GraphicsTweaks,
    painter: Painter,
    teleport: Teleport,
}

impl DebugOverlayState {
    pub const fn new() -> Self {
        Self {
            top_bar_visible: true,
            graphics_opened: false,
            gpu_stats_opened: false,
            camera_opened: false,
            chunks_opened: false,
            painter_opened: false,
            teleport_opened: false,
            graphics_tweaks: GraphicsTweaks::new(),
            painter: Painter::new(),
            teleport: Teleport::new(),
        }
    }

    // TODO: Shift+F3 shortcut to hide menu_bar
    /// Draws UI for EGUI overlay
    pub fn draw<'a>(&mut self, payload: &'a mut DebugPayload) -> impl FnMut(&mut Ui) {
        let DebugPayload {
            game,
            camera,
            chunk_manager,
            renderer,
        } = payload;

        |ui: &mut Ui| {
            if self.top_bar_visible {
                Panel::top("menu_bar").show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        global_theme_preference_buttons(ui);
                        ui.separator();
                        ui.menu_button("Game", |menu| {
                            if menu.button("GPU Stats").clicked() {
                                self.gpu_stats_opened = true;
                            }
                            if menu.button("Graphics").clicked() {
                                self.graphics_opened = true;
                            }
                        });
                        ui.menu_button("Scene", |menu| {
                            if menu.button("Camera").clicked() {
                                self.camera_opened = true;
                            }
                            if menu.button("ChunkManager").clicked() {
                                self.chunks_opened = true;
                            }
                            if menu.button("Reset Camera").clicked() {
                                camera.f_pos = Camera::DEFAULT_POSITION;
                                camera.f_rot = Camera::DEFAULT_ORIENTATION;
                                camera.set_mode(CameraMode::FirstPerson);
                            }
                        });
                        ui.menu_button("Cheats", |menu| {
                            if menu.button("Painter").clicked() {
                                self.painter_opened = true;
                            }
                            if menu.button("Teleport").clicked() {
                                self.teleport_opened = true;
                            }
                        });
                        ui.separator();
                        ui.label(format!(
                            "FPS: {:.1} ({}ms)",
                            game.clock.stats().avg_tps,
                            game.clock.stats().avg_tick_dur.as_millis(),
                        ));
                    })
                });
            }

            Window::new("GPU Stats")
                .open(&mut self.gpu_stats_opened)
                .resizable(false)
                .show(ui, |ui| {
                    ui.label(format!("wgpu Backend: {}", renderer.graphics_backend));
                    if renderer.timings {
                        ui.collapsing("Timings", |ui| {
                            renderer.timings().iter().for_each(|timing| {
                                ui.label(format!(
                                    "{0:1$}{2}: {3:.3}ms",
                                    ' ',
                                    timing.0 as usize + 1,
                                    timing.1,
                                    timing.2 * 1000.0
                                ));
                            });
                        });
                    } else {
                        ui.label("Timings: not supported");
                    }
                    ui.collapsing("Buffers", |ui| {
                        let (terrain_vertices, terrain_indices) = chunk_manager
                            .terrain
                            .values()
                            .fold((0, 0), |(vertices, indices), chunk| {
                                (
                                    vertices + chunk.vertex_buffer.length(),
                                    indices + chunk.index_buffer.length(),
                                )
                            });
                        ui.label("Terrain Chunks:");
                        ui.label(format!("\tVertices: {}", terrain_vertices));
                        ui.label(format!("\tIndices: {}", terrain_indices));
                    });
                });

            Window::new("Graphics")
                .open(&mut self.graphics_opened)
                .resizable(false)
                .show(ui, |ui| {
                    Grid::new("camera_tweaks")
                        .num_columns(2)
                        .striped(true)
                        .show(ui, |ui| {
                            ui.checkbox(&mut self.graphics_tweaks.vsync, "VSync");
                            ui.end_row();

                            ui.label("Target FPS");
                            ui.add(
                                Slider::new(
                                    &mut self.graphics_tweaks.fps,
                                    Settings::FPS_MIN..=Settings::FPS_MAX,
                                )
                                .integer(),
                            );
                            ui.end_row();

                            ui.label("Background FPS");
                            ui.add(
                                Slider::new(
                                    &mut self.graphics_tweaks.background_fps,
                                    Settings::FPS_MIN..=Settings::FPS_MAX,
                                )
                                .integer(),
                            );
                            ui.end_row();
                        });

                    ui.horizontal(|ui| {
                        if ui.button("Reset").clicked() {
                            self.graphics_tweaks = GraphicsTweaks::new();
                        }
                        if ui.button("Apply").clicked() {
                            game.settings.fps = self.graphics_tweaks.fps;
                            game.settings.background_fps = self.graphics_tweaks.background_fps;
                            let _ = game
                                .proxy
                                .send_event(InternalEvent::Vsync(self.graphics_tweaks.vsync));
                        }
                    });
                });

            Window::new("Camera")
                .open(&mut self.camera_opened)
                .resizable(false)
                .show(ui, |ui| {
                    ui.collapsing("Tweaks", |ui| {
                        Grid::new("camera_tweaks")
                            .num_columns(2)
                            .striped(true)
                            .show(ui, |ui| {
                                ui.label("Mode");
                                ui.vertical(|ui| {
                                    if ui
                                        .add(RadioButton::new(
                                            matches!(camera.mode, CameraMode::FirstPerson { .. }),
                                            "First Person",
                                        ))
                                        .clicked()
                                    {
                                        camera.set_mode(CameraMode::FirstPerson);
                                    }
                                    if ui
                                        .add(RadioButton::new(
                                            matches!(camera.mode, CameraMode::ThirdPerson { .. }),
                                            "Third Person",
                                        ))
                                        .clicked()
                                    {
                                        camera.set_mode(CameraMode::ThirdPerson);
                                    }
                                });
                                ui.end_row();

                                ui.checkbox(&mut camera.smooth_position, "Smooth position");
                                ui.end_row();

                                ui.checkbox(&mut camera.smooth_rotation, "Smooth rotation");
                                ui.end_row();

                                ui.label("Speed");
                                ui.add(
                                    Slider::new(
                                        &mut camera.speed,
                                        Camera::MIN_SPEED..=Camera::MAX_SPEED,
                                    )
                                    .logarithmic(true)
                                    .max_decimals(0),
                                );
                                ui.end_row();

                                ui.label("FOV");
                                ui.add(
                                    Slider::new(
                                        &mut camera.f_fov,
                                        Camera::MIN_FOV..=Camera::MAX_FOV,
                                    )
                                    .custom_formatter(
                                        |fov, _| format!("{:.1}° ({:.2})", fov.to_degrees(), fov),
                                    ),
                                );
                                ui.end_row();

                                ui.label("Z Near");
                                ui.add(
                                    Slider::new(
                                        &mut camera.near,
                                        Camera::MIN_Z_NEAR..=Camera::MAX_Z_NEAR,
                                    )
                                    .max_decimals(3),
                                );
                                ui.end_row();

                                ui.label("Z Far");
                                ui.add(
                                    Slider::new(
                                        &mut camera.far,
                                        Camera::MIN_Z_FAR..=Camera::MAX_Z_FAR,
                                    )
                                    .max_decimals(1),
                                );
                                ui.end_row();
                            });
                    });
                    ui.collapsing("Tracker", |ui| {
                        ui.label(format!(
                            "Position: x:{:.3} y:{:.3} z:{:.3}\n\
                        Yaw: {:.3} ({:.2})\n\
                        Pitch: {:.3} ({:.2})\n\
                        Distance: {:.2}\n\
                        FOV: {:.3} {:.2}\n\
                        {:#?}",
                            camera.pos.x,
                            camera.pos.y,
                            camera.pos.z,
                            camera.rot.x,
                            camera.rot.x.to_degrees(),
                            camera.rot.y,
                            camera.rot.y.to_degrees(),
                            camera.dist,
                            camera.fov,
                            camera.fov.to_degrees(),
                            camera.mode
                        ));
                    });
                    ui.collapsing("Future Tracker", |ui| {
                        ui.label(format!(
                            "Position: x:{:.3} y:{:.3} z:{:.3}\n\
                        Yaw: {:.3} ({:.2})\n\
                        Pitch: {:.3} ({:.2})\n\
                        Distance: {:.2}\n\
                        FOV: {:.3} {:.2}\n",
                            camera.f_pos.x,
                            camera.f_pos.y,
                            camera.f_pos.z,
                            camera.f_rot.x,
                            camera.f_rot.x.to_degrees(),
                            camera.f_rot.y,
                            camera.f_rot.y.to_degrees(),
                            camera.f_dist,
                            camera.f_fov,
                            camera.f_fov.to_degrees(),
                        ));
                    });
                });

            Window::new("ChunkManager")
                .open(&mut self.chunks_opened)
                .resizable(false)
                .show(ui, |ui| {
                    ui.collapsing("Tweaks", |ui| {
                        Grid::new("chunks_tweaks")
                            .num_columns(2)
                            .striped(true)
                            .show(ui, |ui| {
                                ui.label("Draw distance");
                                ui.add(
                                    DragValue::new(&mut chunk_manager.draw_distance)
                                        .fixed_decimals(0)
                                        .speed(1.0)
                                        .range(
                                            ChunkManager::MIN_DRAW_DISTANCE
                                                ..=ChunkManager::MAX_DRAW_DISTANCE,
                                        ),
                                );
                                ui.end_row();

                                if ui.button("Clear Mesh").clicked() {
                                    chunk_manager.clear_mesh();
                                }
                                ui.end_row();

                                if ui.button("Cleanup").clicked() {
                                    // TODO: Make GC tick
                                    chunk_manager.cleanup();
                                }
                                ui.end_row();
                            });
                    });

                    ui.collapsing("Stats", |ui| {
                        Grid::new("chunk_manger_stats_grid")
                            .num_columns(2)
                            .striped(true)
                            .show(ui, |ui| {
                                let ChunkManager { logic, terrain, .. } = chunk_manager;

                                ui.label("Logic Chunks:");
                                ui.label(format!("{} ({})", logic.len(), logic.capacity()));
                                ui.end_row();

                                ui.label("Terrain Chunks:");
                                ui.label(format!("{} ({})", terrain.len(), terrain.capacity()));
                                ui.end_row();
                            });
                    });
                });

            Window::new("Painter")
                .open(&mut self.painter_opened)
                .resizable(false)
                .show(ui, |ui| {
                    ui.add(
                        DragValue::new(&mut self.painter.block)
                            .range(Block::MIN..=Block::MAX)
                            .custom_formatter(|id, _| {
                                format!("Selected Block: {:?}", Block::from(id as BlockRepr))
                            }),
                    );

                    ui.group(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label("Block Changer");

                                if ui.button("Set").clicked() {
                                    if let Some(chunk) = chunk_manager
                                        .logic
                                        .get_mut(&self.painter.block_pos.to_chunk_id())
                                    {
                                        chunk.blocks_mut()
                                            [self.painter.block_pos.to_block().flatten()] =
                                            Block::from(self.painter.block);
                                    }
                                }
                            });

                            ui.horizontal(|ui| {
                                ui.add(
                                    DragValue::new(&mut self.painter.block_pos.x)
                                        .prefix("x: ")
                                        .fixed_decimals(0)
                                        .speed(1.0),
                                );
                                ui.add(
                                    DragValue::new(&mut self.painter.block_pos.y)
                                        .prefix("y: ")
                                        .fixed_decimals(0)
                                        .speed(1.0),
                                );
                                ui.add(
                                    DragValue::new(&mut self.painter.block_pos.z)
                                        .prefix("z: ")
                                        .fixed_decimals(0)
                                        .speed(1.0),
                                );
                            });
                        });
                    });

                    ui.group(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label("Chunk Filler");
                                if ui.button("Fill").clicked() {
                                    if let Some(chunk) =
                                        chunk_manager.logic.get_mut(&self.painter.chunk_id)
                                    {
                                        *chunk.blocks_mut() =
                                            [Block::from(self.painter.block); CHUNK_CUBE];
                                    }
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.add(
                                    DragValue::new(&mut self.painter.chunk_id.x)
                                        .prefix("x: ")
                                        .fixed_decimals(0)
                                        .speed(1.0),
                                );
                                ui.add(
                                    DragValue::new(&mut self.painter.chunk_id.y)
                                        .prefix("y: ")
                                        .fixed_decimals(0)
                                        .speed(1.0),
                                );
                                ui.add(
                                    DragValue::new(&mut self.painter.chunk_id.z)
                                        .prefix("z: ")
                                        .fixed_decimals(0)
                                        .speed(1.0),
                                );
                            });
                        });
                    });

                    // TODO: Add button to set position to camera
                    if ui.button("Reset").clicked() {
                        self.painter = Painter::new();
                    }
                });

            Window::new("Teleport")
                .open(&mut self.teleport_opened)
                .resizable(false)
                .show(ui, |ui| {
                    Grid::new("teleport").num_columns(3).show(ui, |ui| {
                        ui.add(
                            DragValue::new(&mut self.teleport.target_pos.x)
                                .prefix("x: ")
                                .fixed_decimals(0)
                                .speed(1.0),
                        );
                        ui.add(
                            DragValue::new(&mut self.teleport.target_pos.y)
                                .prefix("y: ")
                                .fixed_decimals(0)
                                .speed(1.0),
                        );
                        ui.add(
                            DragValue::new(&mut self.teleport.target_pos.z)
                                .prefix("z: ")
                                .fixed_decimals(0)
                                .speed(1.0),
                        );
                        ui.end_row();

                        if ui.button("Reset").clicked() {
                            self.teleport = Teleport::new();
                        }
                        if ui.button("Player Position").clicked() {
                            self.teleport.target_pos = GlobalCoord::from_vec3(camera.pos);
                        }
                        if ui.button("Teleport").clicked() {
                            camera.f_pos = self.teleport.target_pos.as_vec();
                        }
                    });
                });
        }
    }
}

pub struct GraphicsTweaks {
    fps: u16,
    background_fps: u16,
    // TODO: Move to settings
    vsync: bool,
}

impl GraphicsTweaks {
    pub const fn new() -> Self {
        Self {
            fps: Settings::DEFAULT_FPS,
            background_fps: Settings::BACKGROUND_FPS,
            vsync: true,
        }
    }
}

pub struct Painter {
    block_pos: GlobalCoord,
    chunk_id: ChunkId,
    block: BlockRepr,
}

impl Painter {
    pub const fn new() -> Self {
        Self {
            block_pos: GlobalCoord::ZERO,
            chunk_id: ChunkId::ZERO,
            block: Block::Stone as BlockRepr,
        }
    }
}

pub struct Teleport {
    target_pos: GlobalCoord,
}

impl Teleport {
    pub const fn new() -> Self {
        Self {
            target_pos: GlobalCoord::ZERO,
        }
    }
}
