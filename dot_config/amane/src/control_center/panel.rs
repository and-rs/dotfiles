use std::{cell::RefCell, collections::HashMap, time::Duration};

use amane::{Button, Column, Monitor, Rectangle, Row, Size, Widget};

use super::{Section, battery, bluetooth, tray, wifi};
use crate::{
    components::{
        Button as UiButton, Variant,
        reveal::{self, Swap},
    },
    design::{self, control_center as layout, padding, spacing},
    theme::Theme,
};

thread_local! {
    static PANELS: RefCell<HashMap<String, Panel>> = RefCell::default();
}

type Body = Box<dyn Fn(&Theme, &mut tray::PageReveal, Duration) -> Box<dyn Widget>>;

#[derive(Default)]
struct Panel {
    tab: Swap<Section>,
    tray_page: tray::PageReveal,
    body: Option<Body>,
}

pub(super) fn unmount(output: &str) {
    PANELS.with_borrow_mut(|panels| panels.remove(output));
}

pub(super) fn view(
    monitor: &Monitor,
    section: Section,
    theme: &Theme,
    duration: Duration,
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
    let body = PANELS.with_borrow_mut(|panels| {
        let panel = panels.entry(monitor.name.clone()).or_default();
        if section != Section::Tray {
            panel.tray_page = tray::PageReveal::default();
        }
        if reveal::interactive() {
            panel.body = Some(snapshot(section, body_width, body_budget));
        }
        let build = panel
            .body
            .get_or_insert_with(|| snapshot(section, body_width, body_budget));
        let tab = panel.tab.frame(section, duration);
        tab.render(theme, |_| {
            build(theme, &mut panel.tray_page, tab.child_duration(duration))
        })
    });
    let height = match body.height() {
        Size::Fixed(height) => height + reserved_height,
        Size::Parent => height,
    };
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

fn snapshot(section: Section, width: f32, budget: f32) -> Body {
    match section {
        Section::Tray => Box::new(tray::snapshot(width, budget)),
        Section::Bluetooth => {
            let build = bluetooth::view_snapshot(width, budget);
            Box::new(move |theme, _, _| Box::new(build(theme)))
        }
        Section::Wifi => {
            let build = wifi::snapshot(width);
            Box::new(move |theme, _, _| Box::new(build(theme)))
        }
        Section::Battery => {
            let build = battery::snapshot(width);
            Box::new(move |theme, _, _| Box::new(build(theme)))
        }
    }
}
