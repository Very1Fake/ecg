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
pub mod error;
pub mod event;
pub mod render;
pub mod scene;
pub mod settings;
pub mod types;
pub mod utils;
pub mod window;

use crate::{
    event::InternalEvent, scene::Scene, settings::Settings, types::EventLoopProxy, window::Window,
};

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
    /// Event loop proxy to send [`InternalEvent`]
    pub proxy: EventLoopProxy,
}

/// Game instance
pub struct Game {
    pub window: Option<Window>,

    state: SharedGameState,

    // TODO: PlayStates
    pub scene: Option<Scene>,

    /// Profiler span for measuring event processing.
    ///
    /// Stored here to survive multiple `*_event()` calls. Dropped when frame requests.
    event_span: Option<ProfSpan>,
}

impl Game {
    pub fn new(runtime: Runtime, proxy: EventLoopProxy) -> Self {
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
                proxy,
            },
            scene: None,
            event_span: None,
        }
    }

    // TODO: Decouple event processing from draw calls
    pub fn tick(&mut self) {
        prof!("Game::tick");

        let (Some(window), Some(scene)) = (&mut self.window, &mut self.scene) else {
            return;
        };

        // Update game state
        scene.tick(window, &self.state);

        // Render
        {
            prof!("Render");
            scene.draw(&mut self.state, window);
        }

        {
            // Wait for next frame
            prof!("Sleep");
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

impl ApplicationHandler<InternalEvent> for Game {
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

        self.scene = Some(Scene::new(&mut window));
        self.window = Some(window);
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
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
        span!(_guard, "DeviceEvent");
        // Ignore device events if window is not initialized
        if let Some(window) = &mut self.window
            && let Some(event) = window.handle_device_event(event)
            && let Some(scene) = &mut self.scene
        {
            scene.handle_event(event);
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
                self.tick();
                #[cfg(feature = "tracy")]
                tracy_client::frame_mark();
            }
            event => {
                span!(_guard, "WindowEvent");

                // SAFETY: window is always Some on `window_event()` call
                let window = self.window.as_mut().unwrap();
                // SAFETY: scene is always Some if window is created
                let scene = self.scene.as_mut().unwrap();

                #[cfg(feature = "debug_overlay")]
                if scene.forward_window_event(&event, window.cursor_grabbed()) {
                    return;
                }

                // Ignore window events if window is not initialized
                if let Some(e) = window.handle_window_event(&event) {
                    if scene.handle_event(e) {
                        event_loop.exit();
                    }
                }
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: InternalEvent) {
        match event {
            InternalEvent::Vsync(enable) => {
                if let Some(window) = &mut self.window {
                    window.renderer_mut().set_vsync(enable);
                }
            }
            InternalEvent::Close => event_loop.exit(),
        }
    }
}
