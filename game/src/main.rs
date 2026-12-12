#![windows_subsystem = "windows"]

use tokio::runtime::Builder;
use tracing::{debug, info};

use ecg_game::{
    Game,
    bootstrap::bootstrap,
    consts::{ASYNC_THREADS, BLOCKING_THREADS},
    error::AppError,
    types::EventLoop,
    utils::VERSION,
};
use winit::event_loop::ControlFlow;

#[cfg_attr(feature = "tracy-memory", global_allocator)]
#[cfg(feature = "tracy-memory")]
static GLOBAL: tracy_client::ProfiledAllocator<std::alloc::System> =
    tracy_client::ProfiledAllocator::new(std::alloc::System, 100);

fn main() -> Result<(), AppError> {
    bootstrap()?;

    #[cfg(feature = "tracy")]
    {
        debug!("Starting profiling client");
        let _client = tracy_client::Client::start();
    }

    info!("Starting game instance. ECG v{VERSION}");

    let event_loop = EventLoop::with_user_event()
        .build()
        .expect("Failed to create event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    let proxy = event_loop.create_proxy();
    let runtime = Builder::new_multi_thread()
        .worker_threads(ASYNC_THREADS)
        .max_blocking_threads(*BLOCKING_THREADS)
        .build()
        .unwrap();
    let mut game = Game::new(runtime, proxy);

    debug!("Game starts");
    event_loop.run_app(&mut game)?;

    Ok(())
}
