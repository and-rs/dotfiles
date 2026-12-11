//! Shell-wide buttons. Keys identify mounted instances across view rebuilds.
//! Use monitor-scoped keys for controls rendered on multiple monitors.
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};

use amane::{
    Blend, Button as MouseButton, Center, Color, Cursor, Fill, Gradient, Padding, Parent,
    Rectangle, Row, Size, Text, Widget,
};

use super::transition::Transition;
use crate::{
    design,
    theme::{Theme, faded},
};

#[derive(Clone, Copy, Default)]
pub enum Variant {
    #[default]
    Default,
    Secondary,
    Ghost,
    Destructive,
}

#[derive(Clone, Copy, Default)]
struct Interaction {
    hovered: bool,
    pressed: bool,
}

struct Appearance {
    fill: Fill,
    foreground: Color,
    border: Color,
}

struct Mounted {
    pointer: Cell<Interaction>,
    selection: RefCell<Transition>,
}

thread_local! {
    // Weak entries keep transient tray/device controls from retaining UI state forever.
    static MOUNTED: RefCell<HashMap<String, Weak<Mounted>>> = RefCell::default();
}

pub fn track_hover(root: Rectangle) -> Rectangle {
    root.on_hover(|inside| {
        if !inside {
            clear_hover(None);
        }
    })
}

fn set_hovered(state: &Rc<Mounted>, inside: bool) {
    if inside {
        clear_hover(Some(state));
        let mut value = state.pointer.get();
        value.hovered = true;
        state.pointer.set(value);
    } else {
        state.pointer.set(Interaction::default());
    }
}

fn clear_hover(except: Option<&Rc<Mounted>>) {
    MOUNTED.with_borrow(|states| {
        for state in states.values().filter_map(Weak::upgrade) {
            if !except.is_some_and(|keep| Rc::ptr_eq(&state, keep)) {
                state.pointer.set(Interaction::default());
            }
        }
    });
}

fn mounted(key: String, selected: bool) -> Rc<Mounted> {
    MOUNTED.with_borrow_mut(|states| {
        states.retain(|_, state| state.strong_count() > 0);
        if let Some(state) = states.get(&key).and_then(Weak::upgrade) {
            return state;
        }
        let state = Rc::new(Mounted {
            pointer: Cell::default(),
            selection: RefCell::new(Transition::new(selected)),
        });
        states.insert(key, Rc::downgrade(&state));
        state
    })
}

pub fn icon_glyph(glyph: char, color: Color, width: f32) -> Rectangle {
    Rectangle::new()
        .width(width)
        .height(design::size::BUTTON)
        .align_child(Center, Center)
        .child(
            Text::new(glyph.to_string())
                .font(design::ICON_FONT)
                .size(design::ICON_SIZE)
                .color(color)
                .tight(),
        )
}

pub struct Button<'a> {
    key: String,
    label: String,
    theme: &'a Theme,
    variant: Variant,
    selected: bool,
    border: (Color, Color),
    disabled: bool,
    icon: Option<char>,
    trailing_icon: Option<char>,
    width: Option<Size>,
    height: f32,
    padding: Padding,
    content: Option<Box<dyn Widget>>,
    on_click: Option<Box<dyn Fn(MouseButton)>>,
}

impl<'a> Button<'a> {
    pub fn new(key: impl Into<String>, label: impl Into<String>, theme: &'a Theme) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            theme,
            variant: Variant::Default,
            selected: false,
            border: (Color::TRANSPARENT, theme.accent),
            disabled: false,
            icon: None,
            trailing_icon: None,
            width: None,
            height: design::button::HEIGHT,
            padding: design::padding::NORMAL.into(),
            content: None,
            on_click: None,
        }
    }

    pub fn icon_only(key: impl Into<String>, glyph: char, theme: &'a Theme) -> Self {
        Self::new(key, "", theme)
            .variant(Variant::Ghost)
            .icon(glyph)
            .width(design::size::BUTTON)
            .height(design::size::BUTTON)
            .padding(0.0)
    }

    pub fn compact(mut self) -> Self {
        self.height = design::button::COMPACT_HEIGHT;
        self.padding = design::button::COMPACT_PADDING;
        self
    }

    pub fn label_width(&self) -> f32 {
        measured_label_width(&self.theme.body_text(self.label.as_str()))
            + self.padding.left
            + self.padding.right
    }

    pub fn variant(mut self, variant: Variant) -> Self {
        self.variant = variant;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn border_colors(mut self, unselected: Color, selected: Color) -> Self {
        self.border = (unselected, selected);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn icon(mut self, icon: char) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn trailing_icon(mut self, icon: char) -> Self {
        self.trailing_icon = Some(icon);
        self
    }

    pub fn width(mut self, width: impl Into<Size>) -> Self {
        self.width = Some(width.into());
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    /// Rich rows share the same interaction surface without imposing a label layout.
    pub fn content(mut self, content: impl Widget + 'static) -> Self {
        self.content = Some(Box::new(content));
        self
    }

    pub fn on_click(mut self, handler: impl Fn(MouseButton) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    pub fn build(self) -> Rectangle {
        let mounted = super::reveal::interactive().then(|| {
            let state = mounted(self.key.clone(), self.selected);
            if self.disabled {
                state.pointer.set(Interaction::default());
            }
            let selection = state
                .selection
                .borrow_mut()
                .advance(self.selected, self.theme.transition_duration());
            (state, selection)
        });
        let (pointer, progress) = mounted.as_ref().map_or(
            (Interaction::default(), f32::from(self.selected)),
            |(state, selection)| (state.pointer.get(), selection.progress),
        );
        let Appearance {
            fill,
            foreground,
            border,
        } = self.appearance(pointer, progress);
        let horizontal_padding = self.padding.left + self.padding.right;
        let content = self.content.unwrap_or_else(|| {
            let icon = |glyph| icon_glyph(glyph, foreground, design::ICON_SIZE);
            let mut children: Vec<Box<dyn Widget>> = Vec::new();
            if let Some(glyph) = self.icon {
                children.push(Box::new(icon(glyph)));
            }
            if !self.label.is_empty() {
                let label = self.theme.body_text(self.label).color(foreground);
                let mut width = measured_label_width(&label);
                if let Some(Size::Fixed(available)) = self.width {
                    let icons = children.len() + usize::from(self.trailing_icon.is_some());
                    width = width.min(
                        (available
                            - horizontal_padding
                            - icons as f32 * (design::ICON_SIZE + design::spacing::SMALL))
                            .max(0.0),
                    );
                }
                children.push(Box::new(
                    Rectangle::new()
                        .width(width)
                        .height(label.height())
                        .align_child(Center, Center)
                        .child(label.elide().max_lines(1)),
                ));
            }
            if let Some(glyph) = self.trailing_icon {
                children.push(Box::new(icon(glyph)));
            }
            Box::new(Row::new(children).align(Center).gap(design::spacing::SMALL))
        });
        let width = self.width.unwrap_or_else(|| match content.width() {
            Size::Fixed(width) => Size::Fixed(width + horizontal_padding),
            Size::Parent => Parent,
        });
        let surface = Rectangle::new()
            .width(width)
            .height(self.height)
            .padding(self.padding)
            .fill(fill)
            .border(design::BORDER_WIDTH, border)
            .radius(self.theme.radius.normal)
            .clip()
            .align_child(Center, Center)
            .child(Row::new(vec![content]).align(Center));
        let Some((state, selection)) = mounted else {
            return surface;
        };
        // Attach pointer handlers to the outer rectangle so selection transitions
        // do not shift this button's target index in Amane's pointer state.
        let mut surface = selection.over(self.theme, surface);
        if self.disabled {
            // Consume clicks and keep the mounted animation state alive.
            surface = surface.cursor(Cursor::Default).on_click(move |_| {
                let _ = &state;
            });
        } else {
            let hover = state.clone();
            let press = state.clone();
            surface = surface
                .cursor(Cursor::Pointer)
                .on_hover(move |inside| set_hovered(&hover, inside))
                .on_drag(move |_| {
                    let mut value = press.pointer.get();
                    value.pressed = value.hovered;
                    press.pointer.set(value);
                })
                .on_click(move |button| {
                    let mut value = state.pointer.get();
                    value.pressed = false;
                    state.pointer.set(value);
                    if let Some(handler) = &self.on_click {
                        handler(button);
                    }
                });
        }
        surface
    }

    fn appearance(&self, interaction: Interaction, progress: f32) -> Appearance {
        let amount = self.tint_amount(interaction);
        let (fill, foreground) = self.unselected_colors(amount);
        let (unselected_border, selected_border) = self.border;
        let border = blend_color(unselected_border, selected_border, progress);
        if progress == 0.0 {
            return Appearance {
                fill: fill.into(),
                foreground,
                border,
            };
        }
        let accent = self.theme.accent;
        let alpha = design::button::SELECTED_ALPHA + (255.0 * amount).round() as u8;
        let gradient = Gradient::linear(
            0.0,
            [
                (0.0, blend_color(fill, faded(accent, alpha), progress)),
                (1.0, blend_color(fill, faded(accent, 0), progress)),
            ],
        );
        Appearance {
            fill: gradient.into(),
            foreground: Color::blend(foreground, accent, progress),
            border,
        }
    }

    fn tint_amount(&self, interaction: Interaction) -> f32 {
        if self.disabled {
            0.0
        } else if interaction.pressed {
            design::button::PRESSED_TINT
        } else if interaction.hovered {
            design::button::HOVER_TINT
        } else {
            0.0
        }
    }

    fn unselected_colors(&self, amount: f32) -> (Color, Color) {
        let theme = self.theme;
        let (fill, foreground) = match self.variant {
            _ if self.disabled => (theme.surface2, theme.surface4),
            Variant::Default => (theme.accent, theme.bg),
            Variant::Secondary => (theme.surface2, theme.fg),
            Variant::Ghost => (Color::TRANSPARENT, theme.fg),
            Variant::Destructive => (theme.surface2, theme.destructive),
        };
        let fill = if amount > 0.0 {
            tint(fill, foreground, amount)
        } else {
            fill
        };
        (fill, foreground)
    }
}

fn measured_label_width(label: &Text) -> f32 {
    let Size::Fixed(width) = label.width() else {
        unreachable!("unwrapped button labels have measured widths");
    };
    width
}

fn blend_color(from: Color, to: Color, progress: f32) -> Color {
    if progress == 0.0 {
        return from;
    }
    // Blend by visible contribution so transparent stops do not darken the gradient.
    let from_weight = f32::from(from.alpha()) * (1.0 - progress);
    let to_weight = f32::from(to.alpha()) * progress;
    let alpha = from_weight + to_weight;
    if alpha == 0.0 {
        return faded(to, 0);
    }
    let color = Color::blend(from, to, to_weight / alpha);
    Color::rgba(
        color.red(),
        color.green(),
        color.blue(),
        alpha.round() as u8,
    )
}

fn tint(base: Color, foreground: Color, amount: f32) -> Color {
    let with_alpha = |alpha| {
        Color::rgba(
            foreground.red(),
            foreground.green(),
            foreground.blue(),
            alpha,
        )
    };
    match base.alpha() {
        0 => with_alpha((255.0 * amount).round() as u8),
        alpha => Color::blend(base, with_alpha(alpha), amount),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::test_theme as theme;

    #[test]
    fn tint_uses_foreground_rgb_without_its_alpha() {
        let foreground = Color::rgba(100, 150, 200, 90);
        assert_eq!(
            tint(Color::TRANSPARENT, foreground, 0.5),
            Color::rgba(100, 150, 200, 128)
        );
        assert_eq!(
            tint(Color::rgba(0, 50, 100, 70), foreground, 0.5),
            Color::rgba(50, 100, 150, 70)
        );
    }

    #[test]
    fn variants_and_interaction_states_use_theme_colors() {
        let theme = theme();
        for (variant, fill, foreground) in [
            (Variant::Default, theme.accent, theme.bg),
            (Variant::Secondary, theme.surface2, theme.fg),
            (Variant::Ghost, Color::TRANSPARENT, theme.fg),
            (Variant::Destructive, theme.surface2, theme.destructive),
        ] {
            let button = Button::new("colors", "Button", &theme).variant(variant);
            for (interaction, expected_fill) in [
                (Interaction::default(), fill),
                (
                    Interaction {
                        hovered: true,
                        pressed: false,
                    },
                    tint(fill, foreground, design::button::HOVER_TINT),
                ),
                (
                    Interaction {
                        hovered: true,
                        pressed: true,
                    },
                    tint(fill, foreground, design::button::PRESSED_TINT),
                ),
            ] {
                let appearance = button.appearance(interaction, 0.0);
                assert!(matches!(appearance.fill, Fill::Color(color) if color == expected_fill));
                assert_eq!(
                    (appearance.foreground, appearance.border),
                    (foreground, Color::TRANSPARENT)
                );
            }
        }
    }

    #[test]
    fn selected_gradient_stays_visible_when_disabled() {
        let theme = theme();
        let button = Button::new("selected", "Button", &theme);
        let accent_stop = |button: &Button<'_>, interaction| {
            let Appearance {
                fill,
                foreground,
                border,
            } = button.appearance(interaction, 1.0);
            let Fill::Gradient(Gradient::Linear { angle, stops }) = fill else {
                panic!("expected selected gradient");
            };
            assert_eq!(angle, 0.0);
            let [(start, accent), end] = stops.as_slice() else {
                panic!("expected two gradient stops");
            };
            assert_eq!(*start, 0.0);
            assert_eq!(*end, (1.0, faded(theme.accent, 0)));
            assert_eq!((foreground, border), (theme.accent, theme.accent));
            *accent
        };
        let idle = accent_stop(&button, Interaction::default());
        assert_eq!(idle, faded(theme.accent, design::button::SELECTED_ALPHA));
        let hovered = accent_stop(
            &button,
            Interaction {
                hovered: true,
                pressed: false,
            },
        );
        let pressed = Interaction {
            hovered: true,
            pressed: true,
        };
        assert!(hovered.alpha() > idle.alpha());
        assert!(accent_stop(&button, pressed).alpha() > hovered.alpha());
        assert_eq!(accent_stop(&button.disabled(true), pressed), idle);
    }

    #[test]
    fn selection_progress_drives_the_whole_surface() {
        let theme = theme();
        let button = Button::new("progress", "Button", &theme).variant(Variant::Ghost);
        let Appearance {
            fill,
            foreground,
            border,
        } = button.appearance(Interaction::default(), 0.5);
        let Fill::Gradient(Gradient::Linear { stops, .. }) = fill else {
            panic!("expected a fading selected gradient");
        };
        assert_eq!(
            stops[0].1,
            faded(theme.accent, design::button::SELECTED_ALPHA.div_ceil(2))
        );
        assert_eq!(foreground, Color::blend(theme.fg, theme.accent, 0.5));
        assert_eq!(border, faded(theme.accent, 128));

        let idle_border = faded(theme.surface2, 0);
        let button = button.border_colors(idle_border, theme.accent);
        assert_eq!(
            button.appearance(Interaction::default(), 0.0).border,
            idle_border
        );
        assert_eq!(
            button.appearance(Interaction::default(), 0.5).border,
            faded(theme.accent, 128)
        );
    }

    #[test]
    fn keys_preserve_mounted_state_without_retaining_unmounted_controls() {
        let first = mounted("one".into(), true);
        first.pointer.set(Interaction {
            hovered: true,
            pressed: false,
        });
        let rebuilt = mounted("one".into(), false);
        assert!(rebuilt.pointer.get().hovered);
        assert!(!mounted("two".into(), false).pointer.get().hovered);
        drop(rebuilt);
        drop(first);
        let fresh = mounted("one".into(), false);
        assert!(!fresh.pointer.get().hovered);
    }

    #[test]
    fn labels_icons_and_rich_content_share_explicit_dimensions() {
        let theme = theme();
        for button in [
            Button::new("label", "Centered", &theme),
            Button::new("leading", "Centered", &theme).icon('\u{e136}'),
            Button::new("trailing", "Centered", &theme).trailing_icon('\u{e13a}'),
            Button::new("icon", "", &theme).icon('\u{e136}'),
            Button::new("rich", "", &theme).content(Rectangle::new().width(Parent).height(20.0)),
        ] {
            let button = button.width(160.0).build();
            assert_eq!(button.width(), Size::Fixed(160.0));
            assert_eq!(button.height(), Size::Fixed(design::button::HEIGHT));
        }
    }

    #[test]
    fn compact_labels_fit_their_shared_height_and_measured_width() {
        let theme = theme();
        let label = "Power saver";
        let button = Button::new("compact", label, &theme).compact();
        let width = button.label_width();
        let button = button.build();
        assert_eq!(button.width(), Size::Fixed(width));
        assert_eq!(button.height(), Size::Fixed(design::button::COMPACT_HEIGHT));
        let Size::Fixed(label_height) = theme.body_text(label).height() else {
            panic!("expected intrinsic label height");
        };
        let padding = design::button::COMPACT_PADDING;
        assert!(label_height + padding.top + padding.bottom <= design::button::COMPACT_HEIGHT);
    }

    #[test]
    fn disabling_a_button_clears_held_interaction() {
        let theme = theme();
        let state = mounted("disabled".into(), false);
        state.pointer.set(Interaction {
            hovered: true,
            pressed: true,
        });
        let _button = Button::new("disabled", "Disabled", &theme)
            .disabled(true)
            .build();
        assert!(!state.pointer.get().hovered);
        assert!(!state.pointer.get().pressed);
    }

    #[test]
    fn hovering_another_button_or_clearing_hover_resets_previous_state() {
        let first = mounted("hover_first".into(), false);
        let second = mounted("hover_second".into(), false);

        set_hovered(&first, true);
        first.pointer.set(Interaction {
            hovered: true,
            pressed: true,
        });
        set_hovered(&second, true);
        assert!(!first.pointer.get().hovered);
        assert!(!first.pointer.get().pressed);
        assert!(second.pointer.get().hovered);

        clear_hover(None);
        assert!(!second.pointer.get().hovered);
        assert!(!second.pointer.get().pressed);
    }
}
