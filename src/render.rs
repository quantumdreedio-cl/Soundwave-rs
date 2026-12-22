//! The ring window: transparent, borderless, always on top and click-through.
//!
//! `Renderer` owns the window and the GPU state. The event loop lives in `app`.

use std::sync::Arc;

use anyhow::Result;
use winit::dpi::LogicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::platform::windows::WindowAttributesExtWindows;
use winit::window::{Window, WindowLevel};

use crate::analyze::BANDS;

mod gpu;
use gpu::Gpu;

/// Window edge length in logical pixels.
const SIZE: f64 = 220.0;

/// Owns the overlay window and the DX12 surface of the ring.
pub struct Renderer {
    window: Arc<Window>,
    gpu: Gpu,
}

impl Renderer {
    /// Create the overlay window and its graphics surface.
    pub fn new(event_loop: &ActiveEventLoop) -> Result<Self> {
        let attributes = Window::default_attributes()
            .with_title("Soundwave")
            .with_inner_size(LogicalSize::new(SIZE, SIZE))
            .with_active(false)
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_skip_taskbar(true)
            .with_undecorated_shadow(false)
            .with_no_redirection_bitmap(true);
        let window = Arc::new(event_loop.create_window(attributes)?);
        // Styles go on once, before the graphics surface exists.
        crate::win::make_click_through(&window)?;
        let gpu = Gpu::new(Arc::clone(&window))?;
        Ok(Self { window, gpu })
    }

    /// Ask for a new frame.
    pub fn request_redraw(&self) {
        self.window.request_redraw();
    }

    /// Match the swap chain to a new window size.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.gpu.resize(width, height);
    }

    /// Draw one frame with the 32 band levels, 0..1.
    pub fn draw(&mut self, bands: &[f32; BANDS]) {
        self.gpu.render(bands);
    }
}
