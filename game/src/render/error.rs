use thiserror::Error;
use wgpu::{RequestAdapterError, RequestDeviceError};
use winit::error::{EventLoopError, OsError};

/// Represents one of renderer errors
#[derive(Error, Debug)]
pub enum RenderError {
    #[error("Failed to initialize event loop: {0}")]
    EventLoop(#[from] EventLoopError),
    #[error("Failed to create a window: {0}")]
    CreateWindow(OsError),
    #[error("Failed to request a device: {0}")]
    RequestDeviceError(#[from] RequestDeviceError),
    #[error("Supported adapters not found: {0}")]
    AdapterNotFound(#[from] RequestAdapterError),
    #[error("Compatible surface format not found")]
    NoCompatibleSurfaceFormat,
    #[error("Validation error while aquiring new surface texture")]
    SurfaceTextureValidation,
    #[error("Surface were lost")]
    SurfaceLost,
}
