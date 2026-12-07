use std::{env, path::PathBuf, process::Command, thread};

use amane::{Button, Center, Row, Service, children};

use crate::{
    caffeine::{self, Caffeine},
    components::Button as UiButton,
    design, notifications,
    theme::Theme,
};

pub fn view(monitor: &str, theme: &Theme) -> Row {
    let active = Caffeine::read().active;
    let caffeine_icon = if active { '\u{e220}' } else { '\u{e224}' };
    Row::new(children![
        notifications::bell(monitor, theme),
        UiButton::icon_only(format!("caffeine:{monitor}"), caffeine_icon, theme)
            .selected(active)
            .on_click(|button| {
                if button == Button::Left {
                    caffeine::request_toggle();
                }
            })
            .build(),
        UiButton::icon_only(format!("lock:{monitor}"), '\u{e308}', theme)
            .on_click(|button| {
                if button == Button::Left {
                    lock();
                }
            })
            .build(),
    ])
    .align(Center)
    .gap(design::spacing::MEDIUM)
}

fn lock() {
    thread::spawn(|| {
        let config = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
        let Some(config) = config else {
            eprintln!("lock: neither XDG_CONFIG_HOME nor HOME is set");
            return;
        };
        // The existing launcher handles duplicate requests and monitor selection.
        match Command::new(config.join("hypr/hyprlock_launch")).status() {
            Ok(status) if status.success() => {}
            Ok(status) => eprintln!("lock: launcher exited with {status}"),
            Err(error) => eprintln!("lock: {error}"),
        }
    });
}
