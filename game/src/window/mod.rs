use std::sync::Arc;

use common_log::span;
use tokio::runtime::Runtime;
use tracing::{debug, error};
use wgpu::SurfaceTarget;
use winit::{
    dpi::{LogicalSize, PhysicalSize},
    event::Modifiers,
    event_loop::ActiveEventLoop,
    window::{CursorGrabMode, Fullscreen, Window as WinitWindow, WindowAttributes},
};

use crate::{
    consts::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH},
    render::{error::RenderError, renderer::Renderer},
    types::U32x2,
    utils::VERSION,
};

pub mod event;

/// Handler for Winit Window and EventLoop
pub struct Window {
    /// winit window handle
    pub inner: Arc<WinitWindow>,

    renderer: Renderer,

    pub fullscreen: bool,
    pub focused: bool,
    cursor_grabbed: bool,

    modifiers: Modifiers,
}

impl Window {
    pub const INITIAL_WIDTH: u32 = 1280;
    pub const INITIAL_HEIGHT: u32 = 720;
    pub const INITIAL_SIZE: PhysicalSize<u32> =
        PhysicalSize::new(Self::INITIAL_WIDTH, Self::INITIAL_HEIGHT);

    pub fn new(event_loop: &ActiveEventLoop, runtime: &Runtime) -> Result<Self, RenderError> {
        let attrs = WindowAttributes::default()
            .with_resizable(true)
            .with_transparent(false)
            .with_maximized(false)
            .with_min_inner_size(LogicalSize::new(MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT))
            .with_title(format!("ECG v{VERSION}"))
            .with_inner_size(LogicalSize::new(Self::INITIAL_WIDTH, Self::INITIAL_HEIGHT));

        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .map_err(RenderError::CreateWindow)?,
        );

        // TODO: Load `RenderMode` from settings
        let renderer = Renderer::new(
            SurfaceTarget::from(window.clone()),
            window.inner_size(),
            runtime,
        )?;

        Ok(Self {
            inner: window,
            renderer,
            cursor_grabbed: false,
            fullscreen: false,
            focused: false,
            modifiers: Default::default(),
        })
    }

    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    pub fn renderer_mut(&mut self) -> &mut Renderer {
        &mut self.renderer
    }

    pub fn cursor_grabbed(&self) -> bool {
        self.cursor_grabbed
    }

    // TODO: Call only when state changes
    /// Grab cursor and make it invisible
    pub fn grab_cursor(&mut self, grab: bool) {
        self.cursor_grabbed = grab;

        if grab {
            self.inner
                .set_cursor_grab(CursorGrabMode::Locked)
                .unwrap_or_else(|_| error!("Failed to grab cursor"));
        } else {
            self.inner
                .set_cursor_grab(CursorGrabMode::None)
                .unwrap_or_else(|_| error!("Failed to release cursor"));
        }

        self.inner.set_cursor_visible(!grab);
    }

    /// Resizes renderer surface. Returns new window size
    pub fn resize(&mut self) -> U32x2 {
        let size = {
            let PhysicalSize { width, height } = self.inner.inner_size();
            U32x2::new(width, height)
        };

        self.renderer.on_resize(size);
        size
    }

    /// Switches window fullscreen mode.
    pub fn fullscreen(&mut self) {
        span!(_guard, "fullscreen", "Window::fullscreen");

        match self.inner.fullscreen() {
            Some(_) => {
                debug!("Switching to windowed mode");
                self.inner.set_fullscreen(None)
            }
            None => {
                // Available fullscreen modes for primary monitor
                let mut modes = self
                    .inner
                    .primary_monitor()
                    .expect("Can't identify primary monitor")
                    .video_modes()
                    .collect::<Vec<_>>();

                // Sort modes by size
                modes.sort_by_cached_key(|mode| {
                    let size = mode.size();
                    size.height * size.width
                });

                let mode = modes.first().expect("Proper fullscreen mode not found");

                debug!(
                    size = ?mode.size(),
                    bit_depth = mode.bit_depth(),
                    refresh_rate_millihertz = mode.refresh_rate_millihertz(),
                    "Switching to exclusive fullscreen mode"
                );
                self.inner
                    .set_fullscreen(Some(Fullscreen::Exclusive(mode.clone())));
            }
        }
    }
}
