# keyd-app-mapper

A fast, minimal Rust implementation of `keyd-application-mapper` for X11. This is a drop-in replacement for the Python script included with [keyd](https://github.com/rvaiya/keyd), providing the same functionality with lower resource usage.

## Features

- **Event-driven X11 monitoring** — Listens for `_NET_ACTIVE_WINDOW` property changes
- **Robust window detection** — Handles race conditions when windows are created/destroyed
- **Glob pattern matching** — Supports `[class]` and `[class|title]` patterns in `app.conf`
- **Hot reload** — Send `SIGUSR1` to reload configuration without restart
- **Daemonization** — Run in background with `-d` flag
- **Floating window support** — Detects `_NET_WM_STATE_ABOVE` windows

## Installation

### Install

```bash
cargo install --path .
```

This builds a release binary and installs it to `~/.cargo/bin/keyd-app-mapper`. Run the same command again after pulling changes.

### Run at login (systemd user service)

Save as `~/.config/systemd/user/keyd-app-mapper.service`:

```ini
[Unit]
Description=keyd per-application key mapper (X11)
PartOf=graphical-session.target
After=graphical-session.target

[Service]
ExecStart=%h/.cargo/bin/keyd-app-mapper
Restart=on-failure
RestartSec=2

[Install]
WantedBy=graphical-session.target
```

Then:

```bash
systemctl --user daemon-reload
systemctl --user enable --now keyd-app-mapper.service
journalctl --user -u keyd-app-mapper -f   # logs
```

After an upgrade with `cargo install --path .`, run `systemctl --user restart keyd-app-mapper`.

The user must be in the `keyd` group to talk to keyd.

## Usage

```bash
# Run in foreground with verbose output
keyd-app-mapper -v

# Run as daemon
keyd-app-mapper -d

# Use custom config file
keyd-app-mapper -c /path/to/app.conf

# Reload config (send to running daemon)
pkill -USR1 keyd-app-mapper
```

### Command-line Options

| Option | Description |
|--------|-------------|
| `-v, --verbose` | Log active window class and title |
| `-d, --daemonize` | Fork and run in background |
| `-c, --config <PATH>` | Config file path (default: `~/.config/keyd/app.conf`) |

## Configuration

Uses the same `app.conf` format as the original Python script:

```ini
# Match by window class (case-insensitive, glob patterns supported)
[firefox]
alt.] = C-tab
alt.[ = C-S-tab

# Match by class and title
[code|*README*]
alt.s = C-s

# Wildcard matching
[*terminal*]
alt.c = C-S-c
alt.v = C-S-v
```

### Pattern Syntax

- `[class]` — Match window class (WM_CLASS)
- `[class|title]` — Match both class and title
- `*` — Wildcard (matches any characters)
- `?` — Single character wildcard

## Performance Comparison

### vs Python Implementation

| Metric | Rust | Python | Improvement |
|--------|------|--------|-------------|
| **Startup time** | ~12 ms | ~80-150 ms | **6-12x faster** |
| **Memory (RSS)** | ~3 MB | ~15-25 MB | **5-8x less** |
| **Binary size** | 1.4 MB | 23 KB* | — |
| **Dependencies** | None | Python + Xlib | — |

*Python script requires Python interpreter (~50-100 MB) and python-xlib package.

### Event Loop Timing

| Operation | Python | Rust |
|-----------|--------|------|
| X11 event read | ~0.1-0.5 ms | ~0.01-0.1 ms |
| Property lookup | ~0.2-0.6 ms | ~0.1-0.4 ms |
| Config matching | ~0.01-0.1 ms | ~0.001-0.01 ms |
| `keyd bind` call | ~10-30 ms | ~10-30 ms |

> **Note:** The `keyd bind` subprocess call dominates event handling time, making the practical difference minimal during steady-state operation. The main advantages are startup time and memory footprint.

## Architecture

```
keyd-app-mapper/
├── src/
│   ├── main.rs      # CLI, daemonization, event loop
│   ├── config.rs    # app.conf parsing, glob matching
│   ├── x11.rs       # X11 connection, window detection
│   ├── keyd.rs      # keyd IPC (subprocess calls)
│   └── signal.rs    # SIGUSR1 handler for reload
└── Cargo.toml
```

### Event Flow

```
┌─────────────────┐     ┌──────────────────┐     ┌─────────────┐
│  X11 Server     │────▶│  keyd-app-mapper │────▶│  keyd bind  │
│                 │     │                  │     │             │
│ PropertyNotify  │     │ 1. Get class     │     │ reset       │
│ _NET_ACTIVE_    │     │ 2. Get title     │     │ <bindings>  │
│ WINDOW          │     │ 3. Match config  │     │             │
└─────────────────┘     └──────────────────┘     └─────────────┘
```

### Race Condition Handling

When a window is activated, `WM_CLASS` may not be immediately available. The implementation:

1. Subscribes to `PropertyNotify` events on the new window
2. Tracks it as a "pending window"
3. Reads properties when `WM_CLASS` is set
4. Handles `BadWindow` errors gracefully if window is destroyed

## Dependencies

- [x11rb](https://crates.io/crates/x11rb) — Pure Rust X11 protocol implementation
- [glob](https://crates.io/crates/glob) — Pattern matching
- [clap](https://crates.io/crates/clap) — CLI argument parsing
- [nix](https://crates.io/crates/nix) — Unix utilities (signals, file locking)
- [libc](https://crates.io/crates/libc) — Low-level system calls

## Requirements

- Linux with X11 (Wayland not supported)
- [keyd](https://github.com/rvaiya/keyd) installed and running

## License

MIT, the same license as keyd. See [LICENSE](LICENSE).

## Acknowledgments

- Original `keyd-application-mapper` Python script by [rvaiya](https://github.com/rvaiya)
- [keyd](https://github.com/rvaiya/keyd) — A key remapping daemon for Linux

