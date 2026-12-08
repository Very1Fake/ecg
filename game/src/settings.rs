/// Global game settings
pub struct Settings {
    /// Target FPS for the game
    pub fps: u16,
    /// Target FPS for the game while in background
    pub background_fps: u16,
}

impl Settings {
    pub const FPS_MIN: u16 = 10;
    pub const FPS_MAX: u16 = 360;
    pub const DEFAULT_FPS: u16 = 60;
    pub const BACKGROUND_FPS: u16 = 30;

    pub fn new() -> Self {
        Self {
            fps: Self::DEFAULT_FPS,
            background_fps: Self::BACKGROUND_FPS,
        }
    }
}
