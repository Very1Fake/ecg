use std::sync::Arc;

use tokio::runtime::Runtime;
use tracing::{error, warn};
use wgpu::SurfaceTarget;
use winit::{
    dpi::{LogicalSize, PhysicalSize},
    event::Modifiers,
    event_loop::ActiveEventLoop,
    window::{CursorGrabMode, Window as WinitWindow, WindowAttributes},
};

use crate::{
    consts::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH},
    render::{error::RenderError, renderer::Renderer},
    utils::VERSION,
};

use event::Event;

pub mod event;

/// Handler for Winit Window and EventLoop
pub struct Window {
    /// winit window handle
    pub inner: Arc<WinitWindow>,

    renderer: Renderer,

    pub fullscreen: bool,
    pub focused: bool,
    cursor_grabbed: bool,

    events: Vec<Event>,
    modifiers: Modifiers,

    // Deduplicated events
    resized: bool,
    toggle_fullscreen: bool,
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
            events: Vec::new(),
            modifiers: Default::default(),
            resized: false,
            toggle_fullscreen: false,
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

    /// Grab cursor and make it invisible
    pub fn grab_cursor(&mut self, grab: bool) {
        self.cursor_grabbed = grab;

        if grab {
            self.inner
                .set_cursor_grab(CursorGrabMode::Confined)
                .or_else(|_| {
                    warn!("Failed to grab cursor. Retrying in 'Locked' mode");
                    self.inner.set_cursor_grab(CursorGrabMode::Locked)
                })
                .unwrap_or_else(|_| error!("Failed to grab cursor in both modes"));
        } else {
            self.inner
                .set_cursor_grab(CursorGrabMode::None)
                .unwrap_or_else(|_| error!("Failed to release cursor"));
        }

        self.inner.set_cursor_visible(!grab);
    }
}
