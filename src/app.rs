//! App: the event loop. Each frame it reads the loopback capture, analyzes it
//! and draws the ring with the real band levels. Tray, config and the idle
//! stop come in step 4.

use std::time::{Duration, Instant};

use anyhow::Result;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId;

use crate::analyze::{Analyzer, BANDS, BLOCK};
use crate::audio::{Capture, IDLE_AFTER, SilenceWatch};
use crate::render::Renderer;

/// Shortest time between two frames: 60 frames per second.
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// Most blocks read from the ring in one pass (about 0.68 s of audio).
const MAX_BLOCKS: usize = 64;
/// A silent block that lets the bars fall to rest when no packets arrive.
const SILENCE: [f32; BLOCK] = [0.0; BLOCK];

/// Open the ring window, listen to the speakers and draw until Ctrl+C.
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
    state: Option<AppState>,
    next_frame: Instant,
}

struct AppState {
    renderer: Renderer,
    audio: Listener,
}

impl AppState {
    fn new(event_loop: &ActiveEventLoop) -> Result<Self> {
        let renderer = Renderer::new(event_loop)?;
        let audio = Listener::start()?;
        Ok(Self { renderer, audio })
    }
}

/// Turns the loopback stream into the 32 smoothed band levels of the ring.
struct Listener {
    capture: Capture,
    analyzer: Analyzer,
    watch: SilenceWatch,
    blocks: [[f32; BLOCK]; MAX_BLOCKS],
    bands: [f32; BANDS],
    restarts: u64,
}

impl Listener {
    fn start() -> Result<Self> {
        let capture = Capture::start()?;
        let restarts = capture.restarts();
        Ok(Self {
            capture,
            analyzer: Analyzer::new(),
            watch: SilenceWatch::new(IDLE_AFTER),
            blocks: [[0.0; BLOCK]; MAX_BLOCKS],
            bands: [0.0; BANDS],
            restarts,
        })
    }

    /// Read the new audio and return the 32 band levels, 0..1.
    ///
    /// The analyzer keeps its own smoothing, so this never allocates.
    fn levels(&mut self, now: Instant) -> &[f32; BANDS] {
        let read = self.capture.read_blocks(&mut self.blocks);
        let restarts = self.capture.restarts();
        if restarts != self.restarts {
            self.restarts = restarts;
            self.analyzer.reset();
        }
        for block in &self.blocks[..read] {
            self.bands = self.analyzer.process(block).bands;
        }
        if self.watch.is_idle(self.capture.packets(), now) {
            // Loopback sends nothing in silence. Feed a quiet block so that the
            // bars fall to rest instead of holding their last shape.
            self.bands = self.analyzer.process(&SILENCE).bands;
        }
        &self.bands
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        match AppState::new(event_loop) {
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
                    state.renderer.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(state) = &mut self.state {
                    let bands = state.audio.levels(Instant::now());
                    state.renderer.draw(bands);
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
            state.renderer.request_redraw();
        }
    }
}
