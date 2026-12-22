//! The ring window: transparent, borderless, always on top and click-through.
//!
//! Step 2 draws a flat ring: all 32 bars have the same fixed level. The real
//! band levels arrive in step 3.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::platform::windows::WindowAttributesExtWindows;
use winit::window::{Window, WindowId, WindowLevel};

use crate::analyze::BANDS;

mod gpu;
use gpu::Gpu;

/// Window edge length in logical pixels.
const SIZE: f64 = 220.0;
/// Shortest time between two frames: 60 frames per second.
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// Flat ring for step 2: every bar has the same level.
const FLAT: [f32; BANDS] = [0.55; BANDS];

/// Open the ring window and draw until the window is closed or Ctrl+C.
pub fn run() -> Result<()> {
    let event_loop = EventLoop::new()?;
    let mut app = App {
        state: None,
        next_frame: Instant::now(),
    };
    event_loop.run_app(&mut app)?;
    Ok(())
}

struct App {
    state: Option<State>,
    next_frame: Instant,
}

struct State {
    window: Arc<Window>,
    gpu: Gpu,
}

impl State {
    fn new(event_loop: &ActiveEventLoop) -> Result<Self> {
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
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        match State::new(event_loop) {
            Ok(state) => self.state = Some(state),
            Err(err) => {
                log::error!("{err:#}");
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(state) = &mut self.state {
                    state.gpu.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(state) = &mut self.state {
                    state.gpu.render(&FLAT);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        if now < self.next_frame {
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
            return;
        }
        self.next_frame = now + FRAME;
        event_loop.set_control_flow(ControlFlow::Wait);
        if let Some(state) = &self.state {
            state.window.request_redraw();
        }
    }
}
