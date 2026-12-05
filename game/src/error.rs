use thiserror::Error;
use winit::error::EventLoopError;

use crate::{bootstrap::BootstrapError, render::error::RenderError};

#[derive(Error, Debug)]
pub enum AppError {
    /// Error related to bootstrapping
    #[error(transparent)]
    BootstrapError(#[from] BootstrapError),
    /// Error related to rendering
    #[error(transparent)]
    RenderError(#[from] RenderError),
    /// Error related to active event loop
    #[error(transparent)]
    EventLoopError(#[from] EventLoopError),
}
