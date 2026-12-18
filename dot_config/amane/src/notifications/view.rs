use std::{
    cell::RefCell,
    collections::HashMap,
    ops::Range,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use amane::{
    Button, Center, Column, End, Full, Horizontal, Image, Key, Keyboard, Layer, LayerWindow,
    Margin, Monitor, Parent, Rectangle, Row, Service, Size, Stack, Start, TextInput, Vertical,
    Widget, Zone, children,
};

use super::{Entry, Notice, Notifications, Popup};
use crate::{
    components::{
        Button as UiButton, Variant,
        button::icon_glyph,
        reveal::{self, Reveals, Swap},
        scroll_area::anchored_scroll_area,
        timer_bar::timer_bar,
    },
    design::{self, notifications as layout, padding, spacing, typography},
    niri::Niri,
    theme::{Theme, ThemeState, faded},
};

const REPLY_FIELD: &str = "notification_reply";

thread_local! {
    static POPUP_REVEAL: RefCell<Reveals<(Popup, Entry)>> = RefCell::default();
    static SIDEBAR_REVEAL: RefCell<Reveals<Option<u32>>> = RefCell::default();
    static HISTORY_REVEALS: RefCell<HashMap<String, HistoryReveals>> = RefCell::default();
}

pub fn bell(monitor: &str, theme: &Theme) -> Rectangle {
    let state = Notifications::read();
    let count = state
        .entries
        .iter()
        .filter(|entry| entry.undo_until.is_none() && !entry.notice.transient)
        .count();
    let selected = state.monitor.as_deref() == Some(monitor);
    drop(state);
    bell_button(monitor, theme, count, selected)
}

fn bell_button(monitor: &str, theme: &Theme, count: usize, selected: bool) -> Rectangle {
    let monitor = monitor.to_owned();
    let glyph = '\u{e0ce}';
    let mut button = UiButton::icon_only(format!("notifications:{monitor}"), glyph, theme);
    if count > 0 {
        let value = if count > 99 {
            "99+".into()
        } else {
            count.to_string()
        };
        let label = theme.body_text(value).color(theme.accent);
        let Size::Fixed(label_width) = label.width() else {
            unreachable!("an unwrapped count has an intrinsic width");
        };
        let content = Row::new(children![
            Rectangle::new()
                .width(label_width.ceil() + design::BORDER_WIDTH + spacing::TINY)
                .height(design::size::BUTTON)
                .align_child(End, Center)
                .child(label),
            icon_glyph(glyph, theme.fg, design::size::BUTTON),
        ])
        .align(Center);
        button = button.width(Widget::width(&content)).content(content);
    }
    button
        .selected(selected)
        .on_click(move |button| {
            if button == Button::Left {
                TextInput::set_text(REPLY_FIELD, "");
                let mut state = Notifications::write();
                state.reply_to = None;
                state.monitor =
                    (state.monitor.as_deref() != Some(&monitor)).then(|| monitor.clone());
            }
        })
        .build()
}

fn height(widget: &impl Widget) -> f32 {
    match widget.height() {
        Size::Fixed(value) => value,
        Size::Parent => unreachable!("notification content must have intrinsic height"),
    }
}

fn action<'a>(
    key: String,
    label: &str,
    variant: Variant,
    theme: &'a Theme,
    on_click: impl Fn() + 'static,
) -> UiButton<'a> {
    UiButton::new(key, label, theme)
        .variant(variant)
        .height(layout::ACTION_HEIGHT)
        .padding(layout::ACTION_PADDING)
        .on_click(move |button| {
            if button == Button::Left {
                on_click();
            }
        })
}

fn action_rows<'a>(buttons: Vec<UiButton<'a>>, width: f32) -> impl Iterator<Item = Row> + 'a {
    let gap = spacing::EXTRA_SMALL;
    let half = (width - gap).max(0.0) / 2.0;
    let mut buttons = buttons.into_iter().peekable();
    std::iter::from_fn(move || {
        let first = buttons.next()?;
        let row = if first.label_width() <= half
            && let Some(second) = buttons.next_if(|button| button.label_width() <= half)
        {
            children![first.width(half).build(), second.width(half).build()]
        } else {
            children![first.width(width).build()]
        };
        Some(Row::new(row).gap(gap))
    })
}

fn close_button(key: String, theme: &Theme, close: impl Fn() + 'static) -> Rectangle {
    UiButton::icon_only(key, '\u{e4f6}', theme)
        .on_click(move |button| {
            if button == Button::Left {
                close();
            }
        })
        .build()
}

fn reply_editor(placeholder: &str, id: u32, theme: &Theme, editing: bool) -> Column {
    let input = TextInput::new(REPLY_FIELD)
        .placeholder(placeholder)
        .size(typography::BODY_SIZE)
        .color(theme.fg);
    let field = Rectangle::new()
        .width(Parent)
        .height(height(&input) + layout::ACTION_PADDING * 2.0)
        .padding(layout::ACTION_PADDING)
        .fill(theme.surface3)
        .radius(theme.radius.small);
    let field = if editing {
        field.child(
            input
                .focused()
                .on_change(move |_| {
                    // Amane can keep the focus callback until the next input takes focus.
                    if Notifications::read().reply_to != Some(id) {
                        TextInput::set_text(REPLY_FIELD, "");
                    }
                })
                .on_submit(move |reply| {
                    if !reply.trim().is_empty() {
                        Notifications::write().reply(id, &reply, Instant::now());
                        TextInput::set_text(REPLY_FIELD, "");
                    }
                }),
        )
    } else {
        field.child(
            theme
                .text(placeholder)
                .color(faded(theme.fg, 128))
                .elide()
                .max_lines(1),
        )
    };
    Column::new(children![
        field,
        theme.text("Enter to send").color(theme.surface4)
    ])
    .width(Parent)
    .gap(spacing::EXTRA_SMALL)
}

fn card(
    entry: &Entry,
    theme: &Theme,
    width: f32,
    popup: bool,
    timer: Option<(Instant, Duration)>,
    replying: bool,
    show_image: bool,
) -> Rectangle {
    let id = entry.id;
    let surface = if popup { "popup" } else { "history" };
    let notice = &entry.notice;
    let available = (width - padding::NORMAL * 2.0).max(0.0);
    let badge_size = layout::THUMBNAIL.min(available / 3.0);
    let text_width = (available - badge_size - spacing::SMALL).max(0.0);
    let initial = notice
        .app
        .chars()
        .find(|value| value.is_alphanumeric())
        .map(|value| value.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "?".into());
    let badge = Rectangle::new()
        .width(badge_size)
        .height(badge_size)
        .fill(theme.surface2)
        .radius(theme.radius.small)
        .align_child(Center, Center);
    let badge = match notice.image.get().map(super::images::Preview::path) {
        Some(path) if show_image && Image::loaded(path) => badge.fill(Image::contain(path)),
        _ => badge.child(
            theme
                .text(initial)
                .size(typography::HEADLINE_SIZE)
                .weight(typography::HEADLINE_WEIGHT),
        ),
    };

    let mut open_button = None;
    let mut buttons = Vec::new();
    if entry.live {
        for (index, (key, label)) in notice.actions.iter().enumerate() {
            let button_key = format!("notification:{surface}:{id}:action:{index}");
            let focus_window = popup && key == "default";
            let action_key = key.clone();
            let invoke = move || {
                Notifications::write().invoke(id, &action_key, focus_window, Instant::now());
            };
            if focus_window {
                open_button = Some(
                    UiButton::icon_only(button_key, '\u{e5de}', theme)
                        .on_click(move |button| {
                            if button == Button::Left {
                                invoke();
                            }
                        })
                        .build(),
                );
                continue;
            }
            let label = if key == "default" && label.trim().is_empty() {
                "Open"
            } else {
                label.as_str()
            };
            buttons.push(action(button_key, label, Variant::Secondary, theme, invoke));
        }
    }

    let app_name = theme
        .text(&notice.app)
        .color(theme.surface4)
        .elide()
        .max_lines(1);
    let app_header: Box<dyn Widget> = if let Some(button) = open_button {
        let name = Rectangle::new()
            .width(Parent)
            .height(height(&app_name))
            .child(app_name);
        Box::new(
            Row::new(children![name, button])
                .width(Parent)
                .align(Center)
                .gap(spacing::EXTRA_SMALL),
        )
    } else {
        Box::new(app_name)
    };
    let title = theme
        .text(&notice.title)
        .weight(typography::HEADLINE_WEIGHT)
        .wrap()
        .elide()
        .max_lines(2);
    let mut labels = vec![
        app_header,
        Box::new(
            Rectangle::new()
                .width(Parent)
                .height(title.height_in(text_width))
                .child(title),
        ),
    ];
    if let Some(body) = notice
        .body
        .view(theme, text_width, if popup { 4 } else { 6 })
    {
        labels.push(Box::new(body));
    }
    let info = Row::new(children![
        badge,
        Column::new(labels)
            .width(text_width)
            .gap(spacing::EXTRA_SMALL)
    ])
    .width(available)
    .align(Start)
    .gap(spacing::SMALL);
    let mut content = children![info];

    if !popup {
        if entry.live && notice.reply.is_some() {
            buttons.push(action(
                format!("notification:{id}:reply"),
                if replying { "Cancel reply" } else { "Reply" },
                Variant::Secondary,
                theme,
                move || {
                    TextInput::set_text(REPLY_FIELD, "");
                    let mut state = Notifications::write();
                    state.reply_to = (state.reply_to != Some(id)).then_some(id);
                },
            ));
        }
        buttons.push(action(
            format!("notification:{id}:dismiss"),
            "Dismiss",
            Variant::Ghost,
            theme,
            move || Notifications::write().dismiss(id, Instant::now()),
        ));
    }
    content.extend(action_rows(buttons, available).map(|row| Box::new(row) as Box<dyn Widget>));
    if replying && let Some(placeholder) = &notice.reply {
        content.push(Box::new(reply_editor(
            placeholder,
            id,
            theme,
            reveal::interactive(),
        )));
    }
    if let Some((deadline, duration)) = timer {
        content.push(Box::new(timer_bar(available, deadline, duration, theme)));
    }
    let content = Column::new(content).width(Parent).gap(spacing::EXTRA_SMALL);
    let card = Rectangle::new()
        .width(width)
        .height(height(&content) + padding::NORMAL * 2.0)
        .padding(padding::NORMAL)
        .fill(theme.surface1)
        .radius(theme.radius.normal)
        .border(
            design::BORDER_WIDTH,
            if notice.critical {
                theme.destructive
            } else {
                theme.surface4
            },
        )
        .child(content);
    if popup && reveal::interactive() {
        return card.cursor(amane::Cursor::Pointer).on_click(move |button| {
            if button == Button::Left {
                Notifications::write().hide_popup_from_ui(id, Instant::now());
            }
        });
    }
    card
}

fn panel_width(monitor: &Monitor) -> f32 {
    layout::WIDTH.min((monitor.width as f32 - layout::EDGE * 2.0).max(0.0))
}

fn popup_window(width: f32, height: f32) -> LayerWindow {
    LayerWindow::new()
        .width(width)
        .height(height)
        .anchor_vertical(Vertical::Top)
        .anchor_horizontal(Horizontal::Right)
        .margin(Margin {
            top: spacing::EXTRA_SMALL as i32,
            right: spacing::EXTRA_SMALL as i32,
            ..Margin::default()
        })
        .space(Zone::Respect)
        .layer(Layer::Top)
        .namespace("amane_notification")
}

pub fn popup(monitor: &Monitor) -> LayerWindow {
    let width = panel_width(monitor);
    let displayed = if Niri::read().focused_output() == Some(monitor.name.as_str()) {
        let state = Notifications::read();
        if state.monitor.is_some() {
            None
        } else {
            state
                .popup
                .and_then(|popup| Some((popup, state.entry(popup.id)?.clone())))
        }
    } else {
        None
    };
    let theme = &ThemeState::read().theme;
    let Some(frame) = POPUP_REVEAL.with_borrow_mut(|reveal| {
        reveal.frame_by_key(
            &monitor.name,
            displayed,
            theme.transition_duration(),
            |(popup, _)| popup.id,
        )
    }) else {
        return popup_window(width, 0.0).visible(false);
    };
    let _input = frame.with_input();
    let (popup, entry) = &frame.content;
    let timer = popup.deadline.zip(entry.notice.timeout);
    let card = card(entry, theme, width, true, timer, false, true);
    frame
        .window(popup_window(width, height(&card)))
        .child(crate::components::button::track_hover(
            frame.surface(theme, card),
        ))
}

fn close_sidebar() {
    let mut state = Notifications::write();
    state.monitor = None;
    state.reply_to = None;
    TextInput::set_text(REPLY_FIELD, "");
}

#[derive(Default)]
struct HistoryReveals {
    page: Swap<bool>,
    rows: HashMap<u32, Swap<bool>>,
}

#[derive(Default)]
struct HistoryLayout {
    width: f32,
    font: String,
    cards: HashMap<u32, CardHeight>,
}

struct CardHeight {
    notice: Weak<Notice>,
    live: bool,
    replying: bool,
    height: f32,
}

thread_local! {
    static HISTORY_LAYOUT: RefCell<HistoryLayout> = RefCell::default();
}

const UNDO_ROW_HEIGHT: f32 = layout::ACTION_HEIGHT + spacing::TINY + design::timer_bar::HEIGHT;

fn history_card(
    entry: &Entry,
    theme: &Theme,
    width: f32,
    replying: bool,
    images: bool,
) -> Rectangle {
    let id = entry.id;
    if let Some(deadline) = entry.undo_until {
        let undo = action(
            format!("notification:{id}:undo"),
            "Dismissed · Undo",
            Variant::Secondary,
            theme,
            move || Notifications::write().undo(id),
        )
        .width(width)
        .build();
        let content = Column::new(children![
            undo,
            timer_bar(width, deadline, layout::UNDO, theme)
        ])
        .width(Parent)
        .gap(spacing::TINY);
        return Rectangle::new()
            .width(Parent)
            .height(height(&content))
            .child(content);
    }
    card(entry, theme, width, false, None, replying, images)
}

fn history_geometry(
    entries: &[Entry],
    theme: &Theme,
    width: f32,
    reply_to: Option<u32>,
) -> (f32, Vec<(u32, f32)>) {
    HISTORY_LAYOUT.with_borrow_mut(|cache| {
        if cache.width != width || cache.font != theme.font {
            cache.cards.clear();
            cache.width = width;
            cache.font.clone_from(&theme.font);
        }
        cache
            .cards
            .retain(|_, measured| measured.notice.strong_count() != 0);
        let mut top = 0.0;
        let rows = entries
            .iter()
            .map(|entry| {
                let offset = top;
                let replying = reply_to == Some(entry.id);
                top += history_card_height(cache, entry, theme, width, replying)
                    + spacing::EXTRA_SMALL;
                (entry.id, offset)
            })
            .collect();
        ((top - spacing::EXTRA_SMALL).max(0.0), rows)
    })
}

fn history_card_height(
    cache: &mut HistoryLayout,
    entry: &Entry,
    theme: &Theme,
    width: f32,
    replying: bool,
) -> f32 {
    if entry.undo_until.is_some() {
        return UNDO_ROW_HEIGHT;
    }
    let notice = Arc::downgrade(&entry.notice);
    if let Some(measured) = cache.cards.get(&entry.id).filter(|measured| {
        measured.notice.ptr_eq(&notice)
            && measured.live == entry.live
            && measured.replying == replying
    }) {
        return measured.height;
    }
    let _input = reveal::without_input();
    let height = height(&history_card(entry, theme, width, replying, false));
    cache.cards.insert(
        entry.id,
        CardHeight {
            notice,
            live: entry.live,
            replying,
            height,
        },
    );
    height
}

fn visible_rows(rows: &[(u32, f32)], offset: f32, viewport: f32) -> Range<usize> {
    // Keep one row beyond each edge so partial rows don't churn at the boundary.
    let start = rows
        .partition_point(|&(_, top)| top <= offset)
        .saturating_sub(2);
    let end = (rows.partition_point(|&(_, top)| top < offset + viewport) + 1).min(rows.len());
    start..end
}

fn history_list(
    output: &str,
    theme: &Theme,
    width: f32,
    viewport: f32,
    entries: &[Entry],
    reply_to: Option<u32>,
    duration: Duration,
) -> Rectangle {
    let row_frames: Vec<_> = HISTORY_REVEALS.with_borrow_mut(|histories| {
        let rows = &mut histories.entry(output.into()).or_default().rows;
        rows.retain(|id, _| entries.iter().any(|entry| entry.id == *id));
        entries
            .iter()
            .map(|entry| {
                rows.entry(entry.id)
                    .or_default()
                    .frame(entry.undo_until.is_some(), duration)
            })
            .collect()
    });
    let (total, rows) = history_geometry(entries, theme, width, reply_to);
    anchored_scroll_area(
        "notification_history",
        output,
        width,
        viewport,
        total,
        rows.clone(),
        |offset| {
            let visible = visible_rows(&rows, offset, viewport);
            let mut widgets: Vec<Box<dyn Widget>> = Vec::new();
            if visible.start != 0 {
                widgets.push(Box::new(
                    Rectangle::new()
                        .width(Parent)
                        .height(rows[visible.start].1 - spacing::EXTRA_SMALL),
                ));
            }
            for index in visible {
                let entry = &entries[index];
                widgets.push(row_frames[index].render(theme, |_| {
                    Box::new(history_card(
                        entry,
                        theme,
                        width,
                        reply_to == Some(entry.id),
                        true,
                    ))
                }));
            }
            Column::new(widgets).width(Parent).gap(spacing::EXTRA_SMALL)
        },
    )
}

pub fn sidebar_backdrop(monitor: &Monitor) -> LayerWindow {
    let visible = Notifications::read().monitor.as_deref() == Some(monitor.name.as_str());
    LayerWindow::new()
        .width(Full)
        .height(Full)
        .space(Zone::Ignore)
        .layer(Layer::Top)
        .namespace("amane_notification_backdrop")
        .visible(visible)
        .child(
            Rectangle::new()
                .width(Parent)
                .height(Parent)
                .on_click(|_| close_sidebar()),
        )
}

pub fn sidebar(monitor: &Monitor) -> LayerWindow {
    let width = panel_width(monitor);
    let window = LayerWindow::new()
        .width(width)
        .height(Full)
        .anchor_horizontal(Horizontal::Right)
        .margin(Margin {
            top: design::BAR_HEIGHT as i32,
            ..Margin::default()
        })
        .space(Zone::Ignore)
        .layer(Layer::Overlay)
        .keyboard(Keyboard::Exclusive)
        .namespace("amane_notification_history");
    let theme = &ThemeState::read().theme;
    let (frame, entries, running) = {
        let state = Notifications::read();
        let replying = (state.monitor.as_deref() == Some(&monitor.name)).then_some(state.reply_to);
        let Some(frame) = SIDEBAR_REVEAL.with_borrow_mut(|reveal| {
            reveal.frame(&monitor.name, replying, theme.transition_duration())
        }) else {
            HISTORY_REVEALS.with_borrow_mut(|histories| histories.remove(&monitor.name));
            return window.visible(false);
        };
        let entries: Vec<_> = state
            .entries
            .iter()
            .filter(|entry| !entry.notice.transient)
            .cloned()
            .collect();
        (frame, entries, state.running)
    };
    let _input = frame.with_input();
    let inside = (width - padding::NORMAL * 2.0).max(0.0);
    let header = Column::new(children![
        Row::new(children![
            Rectangle::new()
                .width(Parent)
                .height(design::size::BUTTON)
                .align_child(Start, Center)
                .child(
                    theme
                        .text("Notifications")
                        .weight(typography::HEADLINE_WEIGHT)
                ),
            close_button("notification_history:close".into(), theme, close_sidebar),
        ])
        .width(Parent)
        .align(Center),
        action(
            "notification_clear".into(),
            "Clear all",
            Variant::Ghost,
            theme,
            || {
                Notifications::write().clear();
                TextInput::set_text(REPLY_FIELD, "");
            }
        )
        .width(inside)
        .build(),
    ])
    .width(Parent)
    .gap(spacing::EXTRA_SMALL);
    let viewport = (monitor.height as f32
        - design::BAR_HEIGHT
        - padding::NORMAL * 2.0
        - height(&header)
        - spacing::SMALL)
        .max(0.0);
    let empty = entries.is_empty();
    let duration = frame.child_duration(theme.transition_duration());
    let page = HISTORY_REVEALS.with_borrow_mut(|histories| {
        let history = histories.entry(monitor.name.clone()).or_default();
        if empty {
            history.rows.clear();
        }
        history.page.frame(empty, duration)
    });
    let list = if empty {
        let message = if running {
            "All clear"
        } else {
            "Notification service unavailable"
        };
        let message = theme.text(message).color(theme.surface4);
        anchored_scroll_area(
            "notification_history",
            monitor.name.as_str(),
            inside,
            viewport,
            height(&message),
            Vec::new(),
            |_| message,
        )
    } else {
        history_list(
            &monitor.name,
            theme,
            inside,
            viewport,
            &entries,
            frame.content,
            page.child_duration(duration),
        )
    };
    let content = Column::new(children![header, page.surface(theme, list)])
        .width(Parent)
        .gap(spacing::SMALL);
    let panel = Rectangle::new()
        .width(Parent)
        .height(Parent)
        .child(Stack::new(children![
            Rectangle::new()
                .width(Parent)
                .height(Parent)
                .fill(theme.surface1)
                .padding(padding::NORMAL)
                .align_child(Start, Start)
                .child(content),
            Rectangle::new()
                .width(design::BORDER_WIDTH)
                .height(Parent)
                .fill(theme.surface4)
        ]));
    frame
        .window(window)
        .on_key(|key| {
            if key == Key::Escape {
                close_sidebar();
            }
        })
        .child(crate::components::button::track_hover(
            frame.surface(theme, panel),
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme() -> Theme {
        serde_json::from_value(serde_json::json!({
            "bg": "#ffffff", "fg": "#000000", "accent": "#0000ff",
            "success": "#008000", "destructive": "#ff0000",
            "surface1": "#eeeeee", "surface2": "#dddddd",
            "surface3": "#cccccc", "surface4": "#666666", "font": "sans-serif",
            "radius": { "small": 2.0, "normal": 4.0, "large": 6.0 }
        }))
        .unwrap()
    }

    #[test]
    fn bell_button_grows_only_to_fit_the_visible_count() {
        let theme = theme();
        let width = |count| {
            let Size::Fixed(width) = Widget::width(&bell_button("test", &theme, count, true))
            else {
                panic!("bell button must have an intrinsic width");
            };
            width
        };
        assert_eq!(width(0), design::size::BUTTON);
        assert!(width(0) < width(3));
        assert!(width(3) < width(99));
        assert!(width(99) < width(100));
        assert_eq!(width(100), width(101));
    }

    #[test]
    fn action_rows_wrap_in_order_before_clipping_labels_at_full_width() {
        let theme = theme();
        let button = |label: &str| action(label.into(), label, Variant::Secondary, &theme, || {});
        let long = "Don't show this again";
        let oversized = "Don't show this notification on this device again";
        let width = button(long).label_width() + spacing::EXTRA_SMALL;
        assert!(button(oversized).label_width() > width);
        for (labels, count) in [
            (["OK", "No", long], 2),
            (["OK", long, "No"], 3),
            ([long, "OK", "No"], 2),
            ([oversized, "OK", "No"], 2),
        ] {
            let rows: Vec<_> =
                action_rows(labels.into_iter().map(button).collect(), width).collect();
            assert_eq!(rows.len(), count, "{labels:?}");
            for row in rows {
                assert_eq!(height(&row), layout::ACTION_HEIGHT);
                assert_eq!(Widget::width(&row), Size::Fixed(width));
            }
        }
    }

    #[test]
    fn popup_default_action_does_not_add_an_action_row() {
        let theme = theme();
        let popup_height = |actions: &[(&str, &str)]| {
            let mut state = Notifications::default();
            let mut notice = super::super::tests::notice("Message", None);
            notice.actions = actions
                .iter()
                .map(|&(key, label)| (key.into(), label.into()))
                .collect();
            let id = state.submit(0, notice, Instant::now());
            height(&card(
                state.entry(id).unwrap(),
                &theme,
                300.0,
                true,
                None,
                false,
                false,
            ))
        };
        assert_eq!(
            popup_height(&[
                ("archive", "Archive"),
                ("default", "Activate"),
                ("snooze", "Snooze"),
            ]),
            popup_height(&[("archive", "Archive"), ("snooze", "Snooze")]),
        );
    }

    #[test]
    fn timer_bars_are_counted_in_popup_and_undo_geometry() {
        let theme = theme();
        let mut state = Notifications::default();
        let now = Instant::now();
        let duration = Duration::from_secs(5);
        let id = state.submit(
            0,
            super::super::tests::notice("Message", Some(duration)),
            now,
        );
        let entry = state.entry(id).unwrap();
        let width = 300.0;
        let timeless = card(entry, &theme, width, true, None, false, false);
        let timed = card(
            entry,
            &theme,
            width,
            true,
            Some((now + duration, duration)),
            false,
            false,
        );
        assert_eq!(
            height(&timed) - height(&timeless),
            spacing::EXTRA_SMALL + design::timer_bar::HEIGHT
        );

        state.dismiss(id, now);
        let entry = state.entry(id).unwrap();
        let (measured, _) = history_geometry(std::slice::from_ref(entry), &theme, width, None);
        assert_eq!(
            height(&history_card(entry, &theme, width, false, false)),
            measured
        );
    }

    #[test]
    fn full_history_mounts_only_visible_rows_and_neighbours() {
        let rows: Vec<_> = (0..100).map(|id| (id, id as f32 * 70.0)).collect();
        assert_eq!(visible_rows(&rows, 0.0, 560.0), 0..9);
        assert_eq!(visible_rows(&rows, 3500.0, 560.0), 49..59);
        assert_eq!(visible_rows(&rows, 6440.0, 560.0), 91..100);
    }

    #[test]
    fn dismiss_immediately_uses_undo_height_and_preserves_the_scroll_anchor() {
        let theme = theme();
        let mut state = Notifications::default();
        let now = Instant::now();
        let duration = Duration::from_secs(60);
        let mut notice = super::super::tests::notice("Message", None);
        notice.reply = Some("Reply…".into());
        let id = state.submit(0, notice, now);
        let entry = state.entry(id).unwrap();
        let (open_height, _) =
            history_geometry(std::slice::from_ref(entry), &theme, 400.0, Some(id));
        let mut card = Swap::default();
        card.frame(false, duration);

        state.dismiss(id, now);
        let entry = state.entry(id).unwrap();
        let (undo_height, anchors) =
            history_geometry(std::slice::from_ref(entry), &theme, 400.0, None);
        let undo = card
            .frame(entry.undo_until.is_some(), duration)
            .render(&theme, |_| {
                Box::new(history_card(entry, &theme, 400.0, false, false))
            });
        assert!(undo_height < open_height);
        assert_eq!(undo_height, UNDO_ROW_HEIGHT);
        assert_eq!(undo.height(), Size::Fixed(undo_height));
        assert_eq!(anchors, [(id, 0.0)]);
    }
}
