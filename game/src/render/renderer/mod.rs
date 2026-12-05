use std::sync::Arc;

use bytemuck::Pod;
use common_log::span;
use tokio::runtime::Runtime;
use tracing::{error, info, warn};
use wgpu::{
    CommandEncoderDescriptor, CompositeAlphaMode, CurrentSurfaceTexture, Device, DeviceDescriptor,
    ExperimentalFeatures, Features, Instance, InstanceDescriptor, MemoryHints, PowerPreference,
    PresentMode, Queue, RequestAdapterOptions, Surface, SurfaceColorSpace, SurfaceConfiguration,
    SurfaceTarget, TextureUsages, Trace,
};
use wgpu_profiler::{GpuProfiler, GpuProfilerSettings, GpuTimerQueryResult};
use winit::dpi::PhysicalSize;

use crate::{
    render::{renderer::layouts::Layouts, texture::Texture},
    types::{ProfileResult, U32x2},
};

use super::{
    buffer::{Bufferable, Consts, DynamicBuffer},
    error::RenderError,
    pipelines::GlobalsBindGroup,
    shader::ShaderModules,
};

use {drawer::Drawer, pipelines::Pipelines};

pub mod binding;
pub mod drawer;
pub mod layouts;
pub mod pipelines;

/// Represents a render state of the entire game.
/// `Renderer` contains any state necessary to interact
/// with the GPU, along with pipeline state object (PSOs)
/// needed to render different kinds of models.
pub struct Renderer {
    // wgpu related
    pub device: Device,
    pub queue: Queue,
    surface: Surface<'static>,
    pub config: SurfaceConfiguration,

    // Inner state
    vsync: bool,
    resolution: U32x2,
    is_minimized: bool,
    // Whether GPU timings are supported or not
    pub timings: bool,

    // Textures
    depth_texture: Texture,

    _shaders: ShaderModules,
    layouts: Layouts,
    // TODO: With a large number of pipelines, make (re)creation async
    pipelines: Pipelines,

    profiler: GpuProfiler,
    profiler_history: Vec<GpuTimerQueryResult>,

    #[cfg(feature = "debug_overlay")]
    egui: egui_wgpu::Renderer,

    /// Backend API. Used for debug purposes
    graphics_backend: String,
}

impl Renderer {
    pub fn new(
        target: SurfaceTarget<'static>,
        size: PhysicalSize<u32>,
        runtime: &Runtime,
    ) -> Result<Self, RenderError> {
        // Create new API instance (Primary APIs: Vulkan, DX12, Metal)
        let instance = Instance::new(InstanceDescriptor::new_without_display_handle_from_env());
        let surface = match instance.create_surface(target) {
            Ok(s) => s,
            Err(err) => panic!("Failed to create window surface:\n{err}"),
        };

        // Request handle to physical graphical adapter
        // TODO: Parse adapter from env
        let adapter = runtime.block_on(instance.request_adapter(&RequestAdapterOptions {
            power_preference: PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            // NOTE: Enable if ever ported to browsers
            apply_limit_buckets: false,
        }))?;

        let info = adapter.get_info();
        info!(
            ?info.name,
            ?info.vendor,
            ?info.backend,
            ?info.device,
            ?info.device_type,
            "Selected graphic device"
        );
        let graphics_backend = format!("{:?}", &info.backend);

        // device: connection to graphic device
        // queue: commands buffer
        let (device, queue) = runtime.block_on(adapter.request_device(&DeviceDescriptor {
            label: Some("GraphicDevice"),
            required_features: adapter.features()
                - Features::MAPPABLE_PRIMARY_BUFFERS
                - Features::all_experimental_mask(),
            // TODO: Decide wether to support WASM target or not
            required_limits: adapter.limits(),
            experimental_features: ExperimentalFeatures::disabled(),
            memory_hints: MemoryHints::Performance,
            trace: Trace::Off,
        }))?;

        // Making timings optional resolves issue with Apple GPUs on MacOS
        let timings = device
            .features()
            .contains(GpuProfiler::ALL_WGPU_TIMER_FEATURES);
        device.on_uncaptured_error(Arc::new(move |err| {
            error!("{err}");
            panic!("wgpu fatal error:\n{:?}\n{:?}", err, info);
        }));

        let caps = surface.get_capabilities(&adapter);
        let format = *caps
            .formats
            .get(0)
            .ok_or(RenderError::NoCompatibleSurfaceFormat)?;

        info!("Using {format:?} as surface format");

        let config = SurfaceConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: SurfaceColorSpace::Auto,
            width: size.width,
            height: size.height,
            // Rendering mode
            // - Immediate
            // - Fifo: VSync
            // - RelaxedFifo: Adaptive Sync (AMD on Vulkan)
            // - Mailbox: GSync (DX11/12 or NVIDIA on Vulkan)
            // TODO: Add support for switching modes in game settings
            present_mode: PresentMode::AutoVsync,
            desired_maximum_frame_latency: 1,
            alpha_mode: CompositeAlphaMode::Auto,
            view_formats: if format.is_srgb() {
                vec![format.remove_srgb_suffix()]
            } else {
                Vec::new()
            },
        };
        surface.configure(&device, &config);

        let depth_texture = Texture::new_depth(&device, &config, "Depth Texture");

        let shaders = ShaderModules::init_all(&device);
        let layouts = Layouts::new(&device);
        let pipelines = Pipelines::create(&device, &layouts, &shaders, &config);

        let profiler = GpuProfiler::new(
            &device,
            GpuProfilerSettings {
                enable_timer_queries: timings,
                // TODO: Bind to a new debugging feature to disable all debugging
                enable_debug_groups: true,
                max_num_pending_frames: 4,
            },
        )
        .expect("Failed to create GPU profiler");

        #[cfg(feature = "debug_overlay")]
        let egui = egui_wgpu::Renderer::new(
            &device,
            format,
            egui_wgpu::RendererOptions {
                msaa_samples: 1,
                depth_stencil_format: None,
                ..Default::default()
            },
        );

        Ok(Self {
            device,
            queue,
            surface,
            config,

            vsync: true,
            resolution: U32x2::new(size.width, size.height),
            is_minimized: false,
            timings,

            depth_texture,

            layouts,
            _shaders: shaders,
            pipelines,

            profiler,
            profiler_history: Vec::new(),

            #[cfg(feature = "debug_overlay")]
            egui,

            graphics_backend,
        })
    }

    /// Get graphic backend API being used
    pub fn graphics_backend(&self) -> &str {
        &self.graphics_backend
    }

    /// Get current renderer resolution
    pub fn resolution(&self) -> U32x2 {
        self.resolution
    }

    pub fn create_consts<T: Copy + Pod + Bufferable>(&self, values: &[T]) -> Consts<T> {
        Self::create_consts_inner(&self.device, &self.queue, values)
    }

    fn create_consts_inner<T: Copy + Pod + Bufferable>(
        device: &Device,
        queue: &Queue,
        values: &[T],
    ) -> Consts<T> {
        let consts = Consts::new(device, values.len());
        consts.update(queue, values, 0);
        consts
    }

    /// Update constant buffer
    pub fn update_consts<T: Copy + Pod + Bufferable>(&self, consts: &Consts<T>, values: &[T]) {
        consts.update(&self.queue, values, 0)
    }

    // TODO: Update only models
    pub fn update_dynamic_buffer<T: Copy + Pod + Bufferable>(
        &self,
        buffer: &DynamicBuffer<T>,
        values: &[T],
    ) {
        buffer.update(&self.queue, values, 0);
    }

    /// Resize surface to match window dimensions
    pub fn on_resize(&mut self, new: U32x2) {
        // Resize with 0 width and height is used by winit to signal a minimize event on Windows.
        // See: https://github.com/rust-windowing/winit/issues/208
        // Also avoids panic on texture with size of 0,0
        if new.x != 0 && new.y != 0 {
            self.is_minimized = false;

            // Resize surface
            self.resolution = new;
            self.config.width = self.resolution.x;
            self.config.height = self.resolution.y;
            self.surface.configure(&self.device, &self.config);

            // Resize depth texture
            self.depth_texture = Texture::new_depth(&self.device, &self.config, "Depth Texture");
        } else {
            self.is_minimized = true;
        }
    }

    /// Change present mode
    pub fn set_vsync(&mut self, enable: bool) {
        if self.vsync != enable {
            self.vsync = enable;

            self.config.present_mode = if self.vsync {
                PresentMode::AutoVsync
            } else {
                PresentMode::AutoNoVsync
            };

            self.on_resize(self.resolution);
        }
    }

    /// Start frame rendering and create `Drawer`
    /// If there is an intermittent issue with the surface
    /// then Ok(None) will be returned
    pub fn start_frame<'a>(
        &'a mut self,
        globals: &'a GlobalsBindGroup,
    ) -> Result<Option<Drawer<'a>>, RenderError> {
        span!(_guard, "start_frame", "Renderer::start_frame");

        if self.is_minimized {
            return Ok(None);
        }

        // TODO: Offload to ticker thread
        // Try to save the latest profiling results
        if let Some(profile_results) = self
            .profiler
            .process_finished_frame(self.queue.get_timestamp_period())
        {
            self.profiler_history = profile_results;
        }

        // Used to send series of operations to GPU
        let encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("FirstPassEncoder"),
            });

        // The current frame texture to draw
        let texture = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(tex) => tex,
            // If surface lost or outdated, try to recover it by reconfiguring
            CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Suboptimal(_) => {
                warn!("Recreating surface (frame will be missed)");
                self.on_resize(self.resolution);
                return Ok(None);
            }
            // This will be resolved on the next frame
            CurrentSurfaceTexture::Occluded | CurrentSurfaceTexture::Timeout => {
                return Ok(None);
            }
            CurrentSurfaceTexture::Validation => {
                error!("Validation occurred while acquiring surface texture for a new frame");
                return Err(RenderError::SurfaceTextureValidation);
            }
            // TODO: Hook to `device_lost_callback` and try to recreate the surface
            // if device itself was not lost
            CurrentSurfaceTexture::Lost => {
                error!("Validation occurred while acquiring surface texture for a new frame");
                return Err(RenderError::SurfaceLost);
            }
        };

        Ok(Some(Drawer::new(self, encoder, texture, globals)))
    }

    pub fn timings(&self) -> Vec<ProfileResult<'_>> {
        let mut vec = Vec::new();

        fn recursive_map<'a>(
            vec: &mut Vec<ProfileResult<'a>>,
            scope: &'a GpuTimerQueryResult,
            level: u8,
        ) {
            vec.push((
                level,
                &scope.label,
                scope
                    .time
                    .clone()
                    .map_or_default(|time| time.end - time.start),
            ));

            scope
                .nested_queries
                .iter()
                .for_each(|scope| recursive_map(vec, scope, level + 1));
        }

        self.profiler_history
            .iter()
            .for_each(|scope| recursive_map(&mut vec, scope, 0));

        vec
    }
}
