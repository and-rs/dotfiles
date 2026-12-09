use std::{cell::RefCell, collections::HashMap, time::Duration};

use amane::{Button, Column, Monitor, Rectangle, Row, Size, Widget};

use super::{Section, battery, bluetooth, tray, wifi};
use crate::{
    components::{
        Button as UiButton, Variant,
        transition::{Sample, Transition},
    },
    design::{self, control_center as layout, padding, spacing},
    theme::Theme,
};

thread_local! {
    static ENTRANCES: RefCell<HashMap<String, Entrance>> = RefCell::default();
}

pub(super) fn unmount(output: &str) {
    ENTRANCES.with_borrow_mut(|entrances| entrances.remove(output));
}

pub(super) fn view(
    monitor: &Monitor,
    section: Section,
    theme: &Theme,
    on_select: impl Fn(Section) + Clone + 'static,
) -> Rectangle {
    let width = layout::WIDTH.min((monitor.width as f32 - layout::EDGE * 2.0).max(0.0));
    let preferred_height = match section {
        Section::Bluetooth | Section::Tray => layout::LIST_HEIGHT,
        Section::Wifi | Section::Battery => layout::HEIGHT,
    };
    let height =
        preferred_height.min((monitor.height as f32 - layout::TOP - layout::EDGE).max(0.0));
    let body_width = (width - padding::NORMAL * 2.0).max(0.0);
    let reserved_height = padding::NORMAL * 2.0 + layout::TAB_HEIGHT + spacing::SMALL;
    let body_budget = (height - reserved_height).max(0.0);
    let body = match section {
        Section::Tray => tray::view(theme, body_width, body_budget),
        Section::Bluetooth => bluetooth::view(theme, body_width, body_budget),
        Section::Wifi => wifi::view(theme, body_width),
        Section::Battery => battery::view(theme, body_width),
    };
    let height = match Widget::height(&body) {
        Size::Fixed(height) => height + reserved_height,
        Size::Parent => height,
    };
    let body = animated_body(&monitor.name, section, theme, body);
    let tabs = tabs(&monitor.name, section, theme, body_width, on_select);
    Rectangle::new()
        .width(width)
        .height(height)
        .fill(theme.surface1)
        .border(design::BORDER_WIDTH, theme.surface4)
        .radius(theme.radius.normal)
        .padding(padding::NORMAL)
        // Keep clicks in empty panel space away from the outside-click handler.
        .on_click(|_| {})
        .child(
            Column::new(vec![Box::new(tabs), body])
                .width(body_width)
                .gap(spacing::SMALL),
        )
}

fn tabs(
    output: &str,
    selected: Section,
    theme: &Theme,
    width: f32,
    on_select: impl Fn(Section) + Clone + 'static,
) -> Row {
    let count = Section::ALL.len() as f32;
    let tab_width = (width - spacing::SMALL * (count - 1.0)).max(0.0) / count;
    let buttons = Section::ALL
        .into_iter()
        .map(|tab| -> Box<dyn Widget> {
            let label = tab.label();
            let on_select = on_select.clone();
            Box::new(
                UiButton::new(format!("tab:{output}:{label}"), label, theme)
                    .variant(Variant::Ghost)
                    .selected(selected == tab)
                    .width(tab_width)
                    .height(layout::TAB_HEIGHT)
                    .padding(spacing::EXTRA_SMALL)
                    .on_click(move |button| {
                        if button == Button::Left {
                            on_select(tab);
                        }
                    })
                    .build(),
            )
        })
        .collect();
    Row::new(buttons).gap(spacing::SMALL)
}

fn animated_body(output: &str, section: Section, theme: &Theme, body: Column) -> Box<dyn Widget> {
    let frame = ENTRANCES.with_borrow_mut(|entrances| {
        entrances
            .entry(output.to_owned())
            .or_insert_with(|| Entrance::new(section))
            .frame(section, theme.transition_duration())
    });
    if frame.progress >= 1.0 {
        return Box::new(body);
    }
    let surface = Rectangle::new()
        .width(Widget::width(&body))
        .height(Widget::height(&body))
        .child(body);
    Box::new(frame.reveal(theme, surface))
}

struct Entrance {
    section: Section,
    transition: Transition,
}

impl Entrance {
    fn new(section: Section) -> Self {
        Self {
            section,
            // The panel's own reveal handles the first section on open.
            transition: Transition::new(true),
        }
    }

    fn frame(&mut self, section: Section, duration: Duration) -> Sample {
        if self.section != section {
            self.section = section;
            self.transition = Transition::default();
        }
        self.transition.advance(true, duration)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_changed_section_starts_an_entrance() {
        let mut entrance = Entrance::new(Section::Tray);
        let duration = Duration::from_secs(60);
        assert_eq!(entrance.frame(Section::Tray, duration).progress, 1.0);
        assert!(entrance.frame(Section::Wifi, duration).progress < 1.0);
        assert!(entrance.frame(Section::Battery, duration).progress < 1.0);
    }

    #[test]
    fn zero_duration_finishes_an_in_flight_entrance_without_replaying_it() {
        let mut entrance = Entrance::new(Section::Tray);
        let duration = Duration::from_secs(60);
        assert!(entrance.frame(Section::Wifi, duration).progress < 1.0);
        assert_eq!(entrance.frame(Section::Wifi, Duration::ZERO).progress, 1.0);
        assert_eq!(entrance.frame(Section::Wifi, duration).progress, 1.0);
        assert_eq!(entrance.frame(Section::Tray, Duration::ZERO).progress, 1.0);
    }
}
