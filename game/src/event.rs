/// Used to asynchronously change game state
pub enum InternalEvent {
    /// Call [`crate::render::renderer::Renderer::set_vsync()`]
    Vsync(bool),
    /// Close the game
    Close,
}
