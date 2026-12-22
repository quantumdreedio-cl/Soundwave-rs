# Soundwave

A small desktop widget for Windows. It shows a ring of 32 bars that move with
the sound your computer plays.

![Soundwave widget](assets/preview.jpg)

## What it does

- A circular ring of bars that reacts to system audio.
- Transparent, borderless, always on top.
- Clicks pass through by default, so it never blocks your work.
- Runs as one `.exe`. No installer, no background service.
- Uses almost no CPU when nothing plays.

## Requirements

- Windows 10 (version 1903 or newer) or Windows 11.
- A working audio output device.
- Rust 1.87 or newer, only if you build from source.

## Build from source

```sh
git clone https://github.com/quantumdreedio-cl/Soundwave-rs.git
cd Soundwave-rs
cargo build --release
```

The binary is at `target/release/soundwave.exe`. Copy it anywhere and run it.

## Use

Run `soundwave.exe`. A ring appears on the desktop.

- Left-click the tray icon to show or hide the ring.
- Right-click the tray icon for the menu: Show ring, Hide ring, Lock clicks, Quit.
- Hold Ctrl and drag with the left mouse button to move the ring (works in locked mode).
- In unlocked mode (uncheck "Lock clicks"), drag with the left mouse button.
- The ring remembers its position in `config.toml`.

Quit from the tray menu. Closing the window does not leave a process behind.

## Measure the system audio (terminal)

```sh
soundwave.exe --meter
```

Prints 32 band values in dB and the loudness. Press Ctrl+C to stop.

## Settings (`config.toml`)

The file is created next to the executable the first time you move the ring.
Missing keys take the default value.

| Key | Type | Default | Range / notes |
| --- | --- | --- | --- |
| `size` | integer | 220 | Window edge in pixels, 120 to 480 |
| `opacity` | number | 1.0 | Overall opacity, 0.0 to 1.0 |
| `colour` | string | `#33d9f1` | Base colour of the bars as `#rrggbb` |
| `bars` | integer | 32 | Number of bars around the ring, 1 to 32 |
| `x` | integer | (none) | Saved left edge of the window in pixels |
| `y` | integer | (none) | Saved top edge of the window in pixels |

Example:

```toml
size = 260
opacity = 0.8
colour = "#ff8800"
bars = 24
x = 100
y = 200
```

## Performance

Measured on Windows 11 with Task Manager while music plays (default settings,
220 px, 32 bars). Run `scripts/measure.ps1` to reproduce on your machine.

| State | CPU | Memory |
| --- | --- | --- |
| Idle (no sound for 300 ms) | near 0% | under 20 MB |
| Playing | under 1% | under 20 MB |

Notes on the numbers:

- The ring stops drawing after 300 ms of silence. It blocks on a channel and
  wakes only on the next audio block or a tray action.
- While playing, the loop runs at 60 frames per second and reads 512-sample
  blocks at 48 kHz.
- The release build uses `opt-level = 3`, fat LTO, one codegen unit and
  `panic = "abort"`, with symbols stripped.

## Audio capture note

Soundwave uses WASAPI loopback on the default output device. Loopback captures
the audio **before** the system volume and mute. The ring still moves when the
speakers are turned down or muted.

## Windows version limits

- Windows 11: rounded window corners and a soft shadow (DWM attributes).
- Windows 10 (1903 or newer): square corners, no shadow. The widget still
  works; only the polish is missing.
- Older than Windows 10 1903: not supported. The DirectComposition surface
  needs the no-redirection-bitmap window style.
- Only the default output device is captured. Switching devices is picked up
  automatically after a short delay.

## Development

```sh
cargo fmt --all --check
cargo test
cargo clippy --all-targets -- -D warnings
```

On Windows, also run:

```sh
cargo clippy --target x86_64-pc-windows-msvc --all-targets -- -D warnings
```

### Pre-commit hook

A hook is provided in `.githooks/pre-commit`. Install it once:

```sh
git config core.hooksPath .githooks
```

It runs `cargo fmt --check`, `cargo test` and `cargo clippy` before each commit.

### Continuous integration

GitHub Actions builds and tests on Windows and on Linux (host tests only).
See `.github/workflows/ci.yml`.

## License

MIT. See `LICENSE`.
