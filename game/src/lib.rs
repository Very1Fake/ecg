use common::clock::Clock;
use common_log::{ProfSpan, prof, span};
use tokio::runtime::Runtime;
use tracing::{error, info};
use winit::{
    application::ApplicationHandler,
    event::{StartCause, WindowEvent},
    event_loop::ActiveEventLoop,
};

pub mod bootstrap;
pub mod consts;
#[cfg(feature = "debug_overlay")]
pub mod egui;
pub mod error;
pub mod render;
pub mod scene;
pub mod settings;
pub mod types;
pub mod utils;
pub mod window;

#[cfg(feature = "debug_overlay")]
use crate::egui::DebugOverlay;

use crate::{scene::Scene, settings::Settings, window::Window};

// TODO: Add Scene manager
// TODO: Split Game into logic parts: Client and Server with a shared interface
// TODO: Decompose Client into:
// - Drawer (window and graphics, sits on main thread)
// - Sidecar (does parallel tasks)
// - Client (talks to the server and update client-local state)

pub struct SharedGameState {
    pub runtime: Runtime,
    pub settings: Settings,
    pub clock: Clock,
}

/// Game instance
pub struct Game {
    pub window: Option<Window>,

    state: SharedGameState,

    // TODO: PlayStates
    pub scene: Option<Scene>,

    event_span: Option<ProfSpan>,

    // Debug UI
    #[cfg(feature = "debug_overlay")]
    pub overlay: Option<DebugOverlay>,
}

impl Game {
    pub fn new(runtime: Runtime) -> Self {
        // Logging span
        span!(_guard, "GameInit");

        info!("Creating new game instance");

        let settings = Settings::new();
        let clock = Clock::new(settings.background_fps);

        Self {
            window: None,
            state: SharedGameState {
                settings,
                runtime,
                clock,
            },
            scene: None,
            event_span: None,
            #[cfg(feature = "debug_overlay")]
            overlay: None,
        }
    }

    // TODO: Decouple event processing from draw calls
    pub fn tick(&mut self, event_loop: &ActiveEventLoop) {
        span!(_guard, "Tick");
        let exit;

        let (Some(window), Some(scene)) = (&mut self.window, &mut self.scene) else {
            return;
        };

        #[cfg(feature = "debug_overlay")]
        let Some(overlay) = &mut self.overlay else {
            return;
        };

        // Fetch occurred events
        let events = window.fetch_events();

        // Update game state
        {
            span!(_guard, "StateTick");
            exit = scene.tick(
                window,
                &self.state,
                #[cfg(feature = "debug_overlay")]
                overlay,
                events,
            );
        }

        // FIX: Move to draw scope
        #[cfg(feature = "debug_overlay")]
        let overlay_output = scene.show_overlay.then(|| {
            overlay.draw(crate::egui::DebugPayload {
                game: &mut self.state,
                scene,
                renderer: window.renderer_mut(),
            })
        });

        if exit {
            event_loop.exit();
        }

        // Render
        {
            span!(_guard, "Render");

            if let Some(mut drawer) = window
                .renderer_mut()
                .start_frame(&scene.globals_bind_group)
                .expect("Unrecoverable render error when starting a new frame")
            {
                // FIX: tracy
                prof!(guard, "Render::FirstPass");
                scene.draw(drawer.first_pass());
                drop(guard);

                #[cfg(feature = "debug_overlay")]
                if let Some(output) = overlay_output {
                    drawer.draw_overlay(output);
                }
            }
        }

        // Wait for next frame
        if !exit {
            span!(_guard, "Sleep");
            let max_fps = self.state.settings.fps;

            // Lower target frame time when the game window is not focused
            self.state.clock.target = Clock::pace_to_duration(if window.focused {
                max_fps
            } else {
                max_fps.min(self.state.settings.background_fps)
            });

            // Sleep remaining time
            self.state.clock.tick();

            window.inner.request_redraw();

            // Finish tracy frame
            #[cfg(feature = "tracy")]
            common_log::tracy_client::frame_mark();
        }
    }
}

impl ApplicationHandler for Game {
    /// Used only to create a window
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let mut window = match Window::new(event_loop, &self.state.runtime) {
            Ok(window) => window,
            Err(err) => {
                error!(?err, "Failed to create a game window");
                event_loop.exit();
                return;
            }
        };

        #[cfg(feature = "debug_overlay")]
        {
            self.overlay = Some(DebugOverlay::new(window.inner.clone()));
        }

        self.scene = Some(Scene::new(&mut window));
        self.window = Some(window);
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        #[cfg(feature = "debug_overlay")]
        {
            self.overlay = None;
        }

        self.scene = None;
        self.window = None;
    }

    fn new_events(&mut self, _: &ActiveEventLoop, _: StartCause) {
        prof!(span, "HandleEvents");
        self.event_span = Some(span);
    }

    fn device_event(
        &mut self,
        _: &winit::event_loop::ActiveEventLoop,
        _: winit::event::DeviceId,
        event: winit::event::DeviceEvent,
    ) {
        // Ignore device events if window is not initialized
        if let Some(window) = &mut self.window {
            span!(_guard, "DeviceEvent");
            window.handle_device_event(event);
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _: winit::window::WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                self.event_span.take();
                self.tick(event_loop);
                #[cfg(feature = "tracy")]
                tracy_client::frame_mark();
            }
            event => {
                // SAFETY: window is always Some on `window_event()` call
                let window = self.window.as_mut().unwrap();

                #[cfg(feature = "debug_overlay")]
                if let Some(scene) = &self.scene
                    && let Some(overlay) = &mut self.overlay
                {
                    // Let debug UI handle occurred event, if cursor detached from camera
                    if scene.show_overlay && overlay.handle_event(&event, window.cursor_grabbed()) {
                        return;
                    }
                }

                span!(_guard, "WindowEvent");
                window.handle_window_event(event)
            }
        }
    }
}
