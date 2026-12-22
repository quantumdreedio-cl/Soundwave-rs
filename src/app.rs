//! App: config, tray, event loop, dragging and the idle stop.

pub mod config;

#[cfg(windows)]
mod listener;
#[cfg(windows)]
mod run;
#[cfg(windows)]
mod tray;

#[cfg(windows)]
pub use run::run;
