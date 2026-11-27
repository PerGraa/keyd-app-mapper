mod config;
mod x11;
mod keyd;
mod signal;

use clap::Parser;
#[allow(deprecated)]
use nix::fcntl::{flock, FlockArg};
use nix::sys::wait::waitpid;
use nix::unistd::{fork, ForkResult};
use std::fs::{File, OpenOptions};
use std::os::unix::io::AsRawFd;
use std::process;

#[derive(Parser)]
#[command(name = "keyd-application-mapper")]
#[command(about = "Remap keys when window focus changes")]
struct Args {
    /// Fork and run in background
    #[arg(short, long)]
    daemonize: bool,

    /// Log the active window (useful for discovering window and class names)
    #[arg(short, long)]
    verbose: bool,

    /// Config file path
    #[arg(short, long, default_value = "~/.config/keyd/app.conf")]
    config: String,
}

fn expand_path(path: &str) -> String {
    if let Some(stripped) = path.strip_prefix("~/") {
        format!("{}/{}", std::env::var("HOME").unwrap_or_else(|_| "~".to_string()), stripped)
    } else {
        path.to_string()
    }
}

fn lock_file() -> Result<File, Box<dyn std::error::Error>> {
    let lock_path = format!("{}/.config/keyd/app.lock", 
        std::env::var("HOME").unwrap_or_else(|_| "~".to_string()));
    
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)?;
    
    // Using deprecated flock function as Flock::lock requires Flockable trait
    #[allow(deprecated)]
    flock(file.as_raw_fd(), FlockArg::LockExclusiveNonblock)
        .map_err(|e| format!("Only one instance may run at a time: {:?}", e))?;
    
    Ok(file)
}

fn daemonize() -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        match fork()? {
            ForkResult::Parent { child } => {
                waitpid(Some(child), None)?;
                process::exit(0);
            }
            ForkResult::Child => {
                // Continue in child
            }
        }

        match fork()? {
            ForkResult::Parent { .. } => {
                process::exit(0);
            }
            ForkResult::Child => {
                // Continue in grandchild
            }
        }
    }

    // Redirect stdout/stderr to log file
    let log_path = format!("{}/.config/keyd/app.log",
        std::env::var("HOME").unwrap_or_else(|_| "~".to_string()));
    let log_file = File::create(&log_path)?;
    nix::unistd::dup2(log_file.as_raw_fd(), 1)?;
    nix::unistd::dup2(log_file.as_raw_fd(), 2)?;

    Ok(())
}

fn run_event_loop(
    mut config: config::Config,
    mut monitor: x11::X11Monitor,
    verbose: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut last_class = String::new();
    let mut last_title = String::new();

    loop {
        // Check for config reload
        if signal::check_reload_requested() && config.check_and_reload()? {
            eprintln!("Config reloaded");
        }

        // Process events - x11rb's poll_for_event is non-blocking, so we need to poll
        // the file descriptor first. Using a minimal unsafe block for libc::poll is
        // necessary here as nix's poll has lifetime issues with BorrowedFd.
        // This is safe because:
        // 1. We're only reading from the file descriptor, not writing
        // 2. The poll_fd struct is stack-allocated and valid for the call
        // 3. We're using a well-known, stable system call
        use libc::{poll, pollfd, POLLIN};
        
        let mut poll_fd = pollfd {
            fd: monitor.fd(),
            events: POLLIN,
            revents: 0,
        };
        
        let poll_result = unsafe {
            poll(&mut poll_fd as *mut pollfd, 1, -1)
        };
        
        if poll_result > 0 && (poll_fd.revents as i32 & POLLIN as i32) != 0 {
            if let Some(info) = monitor.process_events()? {
                if info.class != last_class || info.title != last_title {
                    last_class = info.class.clone();
                    last_title = info.title.clone();

                    if verbose {
                        eprintln!("Active window: {}|{}", 
                            config::normalize_class(&last_class),
                            config::normalize_title(&last_title));
                    }

                    let bindings = config.lookup_bindings(&last_class, &last_title);
                    if !bindings.is_empty() {
                        keyd::apply_bindings(&bindings)?;
                    } else {
                        // Reset to default bindings when no match
                        keyd::apply_bindings(&[])?;
                    }
                }
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    
    // Expand config path
    let config_path = expand_path(&args.config);
    
    // Check config file exists
    if !std::path::Path::new(&config_path).exists() {
        eprintln!("ERROR: could not find app.conf, make sure it is in {}", config_path);
        process::exit(1);
    }

    // Acquire lock
    let _lock = lock_file()?;

    // Load config
    let config = config::Config::new(&config_path)?;

    // Initialize X11 monitor
    let monitor = x11::X11Monitor::new()?;

    // Setup signal handler
    signal::setup_signal_handler()?;

    // Daemonize if requested
    if args.daemonize {
        daemonize()?;
    }

    // Run event loop
    run_event_loop(config, monitor, args.verbose)?;

    Ok(())
}
