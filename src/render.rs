//! The ring window: transparent, borderless, always on top, click-through
//! by default.
//!
//! `Renderer` owns the window and the GPU state. The event loop lives in `app`.

use std::sync::Arc;

use anyhow::Result;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::platform::windows::WindowAttributesExtWindows;
use winit::window::{Window, WindowLevel};

use crate::analyze::BANDS;
use crate::app::config::Config;

mod gpu;
use gpu::Gpu;

/// Owns the overlay window and the DX12 surface of the ring.
pub struct Renderer {
    window: Arc<Window>,
    gpu: Gpu,
}

impl Renderer {
    /// Create the overlay window and its graphics surface from the settings.
    pub fn new(event_loop: &ActiveEventLoop, config: &Config) -> Result<Self> {
        let edge = f64::from(config.size);
        let mut attributes = Window::default_attributes()
            .with_title("Soundwave")
            .with_inner_size(LogicalSize::new(edge, edge))
            .with_active(false)
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_skip_taskbar(true)
            .with_undecorated_shadow(false)
            .with_no_redirection_bitmap(true);
        if let (Some(x), Some(y)) = (config.x, config.y) {
            attributes = attributes.with_position(PhysicalPosition::new(x, y));
        }
        let window = Arc::new(event_loop.create_window(attributes)?);
        // Styles go on once, before the graphics surface exists.
        crate::win::make_click_through(&window)?;
        crate::win::polish_window(&window);
        let gpu = Gpu::new(
            Arc::clone(&window),
            config.bars,
            config.opacity,
            config.colour_rgb(),
        )?;
        Ok(Self { window, gpu })
    }

    /// Match the swap chain to a new window size.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.gpu.resize(width, height);
    }

    /// Draw one frame with the 32 band levels, 0 to 1.
    pub fn draw(&mut self, bands: &[f32; BANDS]) {
        self.gpu.render(bands);
    }

    /// Window position on the desktop in physical pixels.
    pub fn outer_position(&self) -> Option<PhysicalPosition<i32>> {
        self.window.outer_position().ok()
    }

    /// Window size in physical pixels.
    pub fn size(&self) -> PhysicalSize<u32> {
        self.window.inner_size()
    }

    /// Move the window. Errors (for example a window being torn down) are ignored.
    pub fn set_position(&self, position: PhysicalPosition<i32>) {
        self.window.set_outer_position(position);
    }

    /// Show or hide the window without activation.
    pub fn set_visible(&self, visible: bool) {
        if let Err(err) = crate::win::show_window(&self.window, visible) {
            log::warn!("{err:#}");
        }
    }

    /// Lock (clicks pass through) or unlock (the ring can be dragged) the window.
    pub fn set_click_through(&self, locked: bool) {
        if let Err(err) = crate::win::set_click_through(&self.window, locked) {
            log::warn!("{err:#}");
        }
    }
}
