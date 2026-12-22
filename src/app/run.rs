//! Event loop, dragging and the idle stop.
//!
//! The ring is drawn at 60 frames per second while sound plays. When no
//! packets arrive for 300 ms, the bars fall to rest, the last frame is cleared
//! to transparent and the loop blocks with no timer. New audio from the
//! capture thread or a tray action wakes it again.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::Result;
use tray_icon::TrayIconEvent;
use tray_icon::menu::MenuId;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalPosition;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

use super::config::Config;
use super::listener::Listener;
use super::tray::{Action, Tray};
use crate::analyze::BANDS;
use crate::render::Renderer;
use crate::win;

/// Shortest time between two frames: 60 frames per second.
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// Below this band level the bars are invisible, so the idle stop can run.
const REST_LEVEL: f32 = 0.01;
/// While idle and visible, the loop wakes this often to look for a drag.
const IDLE_POLL: Duration = Duration::from_millis(50);

/// Wakes the event loop: new audio, a menu click or a tray icon click.
pub enum UserEvent {
    Audio,
    Menu(MenuId),
    Tray(TrayIconEvent),
}

/// Open the ring window, listen to the speakers and draw until Quit in the tray.
pub fn run() -> Result<()> {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    let mut app = App {
        state: None,
        next_frame: Instant::now(),
        proxy,
    };
    event_loop.run_app(&mut app)?;
    Ok(())
}

struct App {
    state: Option<AppState>,
    next_frame: Instant,
    proxy: EventLoopProxy<UserEvent>,
}

struct AppState {
    renderer: Renderer,
    listener: Listener,
    tray: Tray,
    config: Config,
    config_path: Option<PathBuf>,
    bands: [f32; BANDS],
    active: bool,
    visible: bool,
    locked: bool,
    drag: Option<Drag>,
}

/// Where a drag started: cursor and window origin in physical pixels.
struct Drag {
    cursor: PhysicalPosition<i32>,
    window: PhysicalPosition<i32>,
}

impl AppState {
    fn new(event_loop: &ActiveEventLoop, proxy: &EventLoopProxy<UserEvent>) -> Result<Self> {
        let config_path = Config::file_path();
        let config = config_path.as_deref().map(Config::load).unwrap_or_default();
        let renderer = Renderer::new(event_loop, &config)?;
        let wake_proxy = proxy.clone();
        let listener = Listener::start(move || {
            let _ = wake_proxy.send_event(UserEvent::Audio);
        })?;
        let locked = true;
        let tray = Tray::new(proxy.clone(), locked)?;
        Ok(Self {
            renderer,
            listener,
            tray,
            config,
            config_path,
            bands: [0.0; BANDS],
            active: true,
            visible: true,
            locked,
            drag: None,
        })
    }

    /// Do a tray action.
    fn action(&mut self, event_loop: &ActiveEventLoop, action: Action) {
        match action {
            Action::Show => self.set_visible(true),
            Action::Hide => self.set_visible(false),
            Action::ToggleVisible => self.set_visible(!self.visible),
            Action::ToggleLock => {
                self.locked = !self.locked;
                self.tray.set_locked(self.locked);
                self.renderer.set_click_through(self.locked);
            }
            Action::Quit => event_loop.exit(),
        }
    }

    fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
        self.renderer.set_visible(visible);
        if visible {
            self.active = true;
        } else {
            self.active = false;
            self.drag = None;
        }
    }

    /// Follow the mouse while the ring is dragged.
    ///
    /// Locked (click-through): hold Ctrl and drag. Unlocked: drag with the
    /// left button. Returns true while a drag is in progress.
    fn drag(&mut self) -> bool {
        if !self.visible {
            self.drag = None;
            return false;
        }
        let Some((x, y, left, ctrl)) = win::pointer() else {
            return self.drag.is_some();
        };
        if !(left && (ctrl || !self.locked)) {
            if self.drag.take().is_some() {
                self.save_position();
            }
            return false;
        }
        if self.drag.is_none() {
            let Some(outer) = self.renderer.outer_position() else {
                return false;
            };
            let size = self.renderer.size();
            let inside = x >= outer.x
                && y >= outer.y
                && x < outer.x + size.width as i32
                && y < outer.y + size.height as i32;
            if !inside {
                return false;
            }
            self.drag = Some(Drag {
                cursor: PhysicalPosition::new(x, y),
                window: outer,
            });
        }
        if let Some(drag) = &self.drag {
            self.renderer.set_position(PhysicalPosition::new(
                drag.window.x + (x - drag.cursor.x),
                drag.window.y + (y - drag.cursor.y),
            ));
        }
        true
    }

    /// Advance the audio analysis and draw one frame. Returns false when the
    /// sound is quiet and the bars have fallen to rest.
    fn frame(&mut self, now: Instant) -> bool {
        let idle = self.listener.is_idle(now);
        let bands = self.listener.bands(idle);
        if idle && bands.iter().all(|&band| band < REST_LEVEL) {
            // Clear the ring once, then let the loop block.
            self.bands = [0.0; BANDS];
            self.renderer.draw(&self.bands);
            return false;
        }
        self.bands = bands;
        self.renderer.draw(&self.bands);
        true
    }

    /// Remember where the ring is after a drag.
    fn save_position(&mut self) {
        let Some(position) = self.renderer.outer_position() else {
            return;
        };
        self.config.x = Some(position.x);
        self.config.y = Some(position.y);
        let Some(path) = &self.config_path else {
            return;
        };
        if let Err(err) = self.config.save(path) {
            log::warn!("{err:#}");
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        match AppState::new(event_loop, &self.proxy) {
            Ok(state) => self.state = Some(state),
            Err(err) => {
                log::error!("{err:#}");
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        let Some(state) = &mut self.state else {
            return;
        };
        match event {
            UserEvent::Audio => {
                if state.visible && !state.active {
                    state.active = true;
                    self.next_frame = Instant::now();
                }
            }
            UserEvent::Menu(id) => {
                if let Some(action) = state.tray.menu_action(&id) {
                    state.action(event_loop, action);
                }
            }
            UserEvent::Tray(event) => {
                if let Some(action) = Tray::icon_action(&event) {
                    state.action(event_loop, action);
                }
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
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(state) = &mut self.state else {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        };
        let dragging = state.drag();
        if dragging {
            state.active = true;
        }
        if !state.active {
            // Hidden: block with no timer. Visible: wake 20 times a second to
            // notice a drag (Ctrl plus left button, or left button alone when
            // unlocked). No frame is drawn and no audio is read while idle.
            if state.visible {
                event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + IDLE_POLL));
            } else {
                event_loop.set_control_flow(ControlFlow::Wait);
            }
            return;
        }
        let now = Instant::now();
        if now < self.next_frame {
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
            return;
        }
        self.next_frame = now + FRAME;
        let running = state.frame(now);
        if !running && !dragging {
            state.active = false;
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + IDLE_POLL));
            return;
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }
}
