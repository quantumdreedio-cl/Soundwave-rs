//! Platform capture backend. Windows uses WASAPI loopback; other systems get a stub.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::Capture;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::Capture;
