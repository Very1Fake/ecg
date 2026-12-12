use winit::{
    event::{DeviceEvent, ElementState, Modifiers, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::{KeyCode, ModifiersKeyState, PhysicalKey},
};

use crate::types::{F32x2, U32x2};

use super::Window;

/// Represents input from keyboard and mouse
#[derive(Clone, Copy, Debug)]
pub enum Input {
    Key(KeyCode),
    Mouse(MouseButton),
}

/// Represents incoming events from window and devices
///
/// Originates from [`WindowEvent`] and [`DeviceEvent`], which are first processed by [`Window`],
/// and then converted into [`Event`]
///
/// Note:
/// - Close events won't reach scenes
#[derive(Clone, Debug)]
pub enum Event {
    /// The window close request
    Close,
    /// The window has been resized
    Resize(U32x2),
    /// The cursor has been moved across the window
    MouseMove(F32x2, bool),
    // A mouse button has been pressed/released
    // TODO: Use this for mouse input after adding GameInputs
    // MouseButton(MouseButton, ElementState),
    /// A mouse wheel has been scrolled
    Zoom(f32, bool),
    // TODO: Add GameInput and keybindings
    /// A keyboard/mouse button has been pressed/released
    Key(Input, ElementState, Modifiers),
    /// The window is (un)focused
    Focused(bool),
}

/// Window logic for processing incoming events
impl Window {
    // TODO: Don't hardcode this
    const MOTION_SENSITIVITY: f32 = 2.5;

    pub fn handle_window_event(&mut self, event: &WindowEvent) -> Option<Event> {
        // TODO: Check out occluded event
        Some(match event {
            WindowEvent::Resized(_) => Event::Resize(self.resize()),
            WindowEvent::CloseRequested => Event::Close,
            WindowEvent::Focused(focused) => {
                self.focused = *focused;
                Event::Focused(*focused)
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                match event.physical_key {
                    PhysicalKey::Code(code) => match code {
                        // Ignore synthetic Tab presses from alt-tabbing
                        KeyCode::Tab if *is_synthetic => return None,
                        // Ignore synthetic Alt-F4
                        KeyCode::F4
                            if matches!(
                                self.modifiers.lalt_state(),
                                ModifiersKeyState::Pressed
                            ) || matches!(
                                self.modifiers.ralt_state(),
                                ModifiersKeyState::Pressed
                            ) =>
                        {
                            return None;
                        }
                        KeyCode::F11 if matches!(event.state, ElementState::Released) => {
                            self.fullscreen();
                            return None;
                        }
                        _ => Event::Key(Input::Key(code), event.state, self.modifiers),
                    },
                    // All keybinds were done to identifiable keycodes
                    PhysicalKey::Unidentified(_) => return None,
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = *modifiers;
                return None;
            }
            WindowEvent::MouseWheel { delta, .. } => Event::Zoom(
                {
                    -(match delta {
                        MouseScrollDelta::LineDelta(_, y) => *y,
                        MouseScrollDelta::PixelDelta(pixel) => (pixel.y * 16.0) as f32,
                    })
                },
                self.cursor_grabbed,
            ),
            WindowEvent::MouseInput { state, button, .. } => {
                Event::Key(Input::Mouse(*button), *state, self.modifiers)
            }
            // TODO: Throw event when UI is implemented
            WindowEvent::ScaleFactorChanged { .. } => Event::Resize(self.resize()),
            _ => return None,
        })
    }

    pub fn handle_device_event(&mut self, event: DeviceEvent) -> Option<Event> {
        #[cfg(target_os = "linux")]
        const MOTION_FIX: f32 = 0.1;
        #[cfg(not(target_os = "linux"))]
        const MOTION_FIX: f32 = 1.0;

        if let DeviceEvent::MouseMotion { delta } = event {
            Some(Event::MouseMove(
                F32x2::new(delta.0 as f32, delta.1 as f32) * Self::MOTION_SENSITIVITY * MOTION_FIX,
                self.cursor_grabbed,
            ))
        } else {
            None
        }
    }
}
