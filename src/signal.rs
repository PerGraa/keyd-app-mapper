use nix::sys::signal::{self, SigHandler, Signal};
use std::sync::atomic::{AtomicBool, Ordering};

static RELOAD_REQUESTED: AtomicBool = AtomicBool::new(false);

pub fn setup_signal_handler() -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        signal::signal(Signal::SIGUSR1, SigHandler::Handler(reload_handler))?;
    }
    Ok(())
}

extern "C" fn reload_handler(_: i32) {
    RELOAD_REQUESTED.store(true, Ordering::Relaxed);
}

pub fn check_reload_requested() -> bool {
    RELOAD_REQUESTED.swap(false, Ordering::Relaxed)
}

