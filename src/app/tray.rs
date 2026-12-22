//! Tray icon and its menu: show, hide, lock clicks and quit.

use std::sync::Arc;

use anyhow::Result;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winit::event_loop::EventLoopProxy;

use super::run::UserEvent;

/// What the user picked in the tray.
pub enum Action {
    Show,
    Hide,
    ToggleVisible,
    ToggleLock,
    Quit,
}

/// Keeps the tray icon alive and maps tray events to actions.
pub struct Tray {
    _icon: TrayIcon,
    show: MenuItem,
    hide: MenuItem,
    lock: CheckMenuItem,
    quit: MenuItem,
}

impl Tray {
    /// Put the icon in the tray and forward its events to the event loop.
    pub fn new(proxy: EventLoopProxy<UserEvent>, locked: bool) -> Result<Self> {
        let show = MenuItem::with_id("show", "Show ring", true, None);
        let hide = MenuItem::with_id("hide", "Hide ring", true, None);
        let lock =
            CheckMenuItem::with_id("lock", "Lock clicks (click-through)", true, locked, None);
        let quit = MenuItem::with_id("quit", "Quit", true, None);
        let separator = PredefinedMenuItem::separator();
        let menu = Menu::new();
        menu.append_items(&[&show, &hide, &lock, &separator, &quit])?;

        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Soundwave")
            .with_icon(ring_icon()?)
            .with_menu_on_left_click(false)
            .build()?;

        // Forward events to the event loop so that it wakes while it blocks.
        let tray_proxy = proxy.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            let _ = tray_proxy.send_event(UserEvent::Tray(event));
        }));
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let _ = proxy.send_event(UserEvent::Menu(event.id));
        })));

        Ok(Self {
            _icon: icon,
            show,
            hide,
            lock,
            quit,
        })
    }

    /// Show or hide the tick on the lock item.
    pub fn set_locked(&self, locked: bool) {
        self.lock.set_checked(locked);
    }

    /// The action of a menu click, if the id is one of our items.
    pub fn menu_action(&self, id: &MenuId) -> Option<Action> {
        if id == self.show.id() {
            Some(Action::Show)
        } else if id == self.hide.id() {
            Some(Action::Hide)
        } else if id == self.lock.id() {
            Some(Action::ToggleLock)
        } else if id == self.quit.id() {
            Some(Action::Quit)
        } else {
            None
        }
    }

    /// The action of a tray icon click: a left click shows or hides the ring.
    pub fn icon_action(event: &TrayIconEvent) -> Option<Action> {
        match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } => Some(Action::ToggleVisible),
            _ => None,
        }
    }
}

/// Draw the tray icon: a small cyan ring, 32 by 32 pixels in RGBA.
fn ring_icon() -> Result<Icon> {
    const SIDE: usize = 32;
    let mut rgba = vec![0u8; SIDE * SIDE * 4];
    for y in 0..SIDE {
        for x in 0..SIDE {
            let dx = x as f32 - 15.5;
            let dy = y as f32 - 15.5;
            let radius = (dx * dx + dy * dy).sqrt();
            let ring = smooth(7.0, 8.5, radius) * (1.0 - smooth(11.5, 13.0, radius));
            let at = (y * SIDE + x) * 4;
            rgba[at] = 0x33;
            rgba[at + 1] = 0xd9;
            rgba[at + 2] = 0xf1;
            rgba[at + 3] = (ring * 255.0).round() as u8;
        }
    }
    Ok(Icon::from_rgba(rgba, SIDE as u32, SIDE as u32)?)
}

fn smooth(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
