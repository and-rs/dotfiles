mod battery;
mod bluetooth;
mod dbus;
mod panel;
mod tray;
mod ui;
mod wifi;

use std::cell::RefCell;

use amane::{
    Button, Center, End, Full, Key, Keyboard, Layer, LayerWindow, Monitor, Padding, Parent,
    Rectangle, Row, Service, Start, Widget, Zone,
};

use crate::{
    components::{Button as UiButton, Variant, reveal::Reveals},
    design::{self, control_center as layout, padding, spacing},
    theme::{Theme, ThemeState},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Section {
    #[default]
    Tray,
    Bluetooth,
    Wifi,
    Battery,
}

thread_local! {
    static REVEAL: RefCell<Reveals<Section>> = RefCell::default();
}

impl Section {
    const ALL: [Self; 4] = [Self::Tray, Self::Bluetooth, Self::Wifi, Self::Battery];

    fn label(self) -> &'static str {
        match self {
            Self::Tray => "Tray",
            Self::Bluetooth => "Bluetooth",
            Self::Wifi => "Wi-Fi",
            Self::Battery => "Battery",
        }
    }

    fn set_active(self, active: bool) {
        if self == Self::Bluetooth {
            bluetooth::set_active(active);
        }
        if self == Self::Tray {
            tray::set_active(active);
        }
    }

    fn indicator(self, theme: &Theme) -> Option<Box<dyn Widget>> {
        match self {
            Self::Tray => Some(Box::new(tray::indicator(theme))),
            Self::Bluetooth => Some(Box::new(bluetooth::indicator(theme))),
            Self::Wifi => Some(Box::new(wifi::indicator(theme))),
            Self::Battery => {
                battery::indicator(theme).map(|view| Box::new(view) as Box<dyn Widget>)
            }
        }
    }
}

#[derive(Default)]
struct ControlCenter {
    monitor: Option<String>,
    section: Section,
}

impl Service for ControlCenter {
    fn new() -> Self {
        Self::default()
    }

    fn listen() {}
}

impl ControlCenter {
    fn open(&mut self, monitor: &str, section: Section) {
        if self.monitor.is_some() && self.section != section {
            self.section.set_active(false);
        }
        self.monitor = Some(monitor.into());
        self.section = section;
        self.section.set_active(true);
    }

    fn close(&mut self) {
        self.monitor = None;
        self.section.set_active(false);
    }
}

pub fn button(monitor: &str, theme: &Theme) -> Rectangle {
    let state = ControlCenter::read();
    let active = state.monitor.as_deref() == Some(monitor);
    let monitor = monitor.to_owned();
    let icons = Section::ALL
        .into_iter()
        .filter_map(|section| section.indicator(theme))
        .collect();
    let icons = Row::new(icons).align(Center).gap(spacing::SMALL);
    UiButton::new(format!("control_center:{monitor}"), "", theme)
        .variant(Variant::Ghost)
        .selected(active)
        .border_colors(theme.surface2, theme.accent)
        .height(design::size::BUTTON)
        .padding(Padding {
            left: padding::NORMAL,
            right: padding::NORMAL,
            top: 0.0,
            bottom: 0.0,
        })
        .content(icons)
        .on_click(move |button| {
            if button != Button::Left {
                return;
            }
            let mut state = ControlCenter::write();
            if state.monitor.as_deref() == Some(&monitor) {
                state.close();
            } else {
                let section = state.section;
                state.open(&monitor, section);
            }
        })
        .build()
}

pub fn view(monitor: &Monitor) -> LayerWindow {
    let window = LayerWindow::new()
        .width(Full)
        .height(Full)
        .layer(Layer::Overlay)
        .space(Zone::Ignore)
        .keyboard(Keyboard::Exclusive)
        .namespace("amane_control_center");
    let section = {
        let state = ControlCenter::read();
        (state.monitor.as_deref() == Some(&monitor.name)).then_some(state.section)
    };
    let theme = &ThemeState::read().theme;
    let Some(frame) = REVEAL.with_borrow_mut(|reveal| {
        reveal.frame(&monitor.name, section, theme.transition_duration())
    }) else {
        panel::unmount(&monitor.name);
        return window.visible(false);
    };
    let name = monitor.name.clone();
    let _input = frame.with_input();
    let panel = panel::view(
        monitor,
        frame.content,
        theme,
        frame.child_duration(theme.transition_duration()),
        move |tab| ControlCenter::write().open(&name, tab),
    );
    frame
        .window(window)
        .on_key(|key| {
            if key == Key::Escape {
                let mut state = ControlCenter::write();
                if state.section != Section::Tray || !tray::escape() {
                    state.close();
                }
            }
        })
        .child(crate::components::button::track_hover(
            Rectangle::new()
                .width(Parent)
                .height(Parent)
                .padding(Padding {
                    top: layout::TOP,
                    right: layout::EDGE,
                    bottom: layout::EDGE,
                    left: layout::EDGE,
                })
                .align_child(End, Start)
                .on_click(|_| ControlCenter::write().close())
                .child(frame.surface(theme, panel)),
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_on_another_monitor_transfers_ownership() {
        let mut state = ControlCenter::default();
        state.open("one", Section::Wifi);
        state.open("two", Section::Bluetooth);
        assert_eq!(state.monitor.as_deref(), Some("two"));
        assert_eq!(state.section, Section::Bluetooth);
    }

    #[test]
    fn backend_updates_do_not_own_panel_visibility_or_selection() {
        let mut state = ControlCenter::default();
        state.open("one", Section::Wifi);
        state.open("one", Section::Battery);
        state.close();
        assert!(state.monitor.is_none());
        assert_eq!(state.section, Section::Battery);
    }
}
