//! Shell-wide buttons. Keys identify mounted instances across view rebuilds.
//! Use monitor-scoped keys for controls rendered on multiple monitors.
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};

use amane::{
    Button as MouseButton, Center, Color, Cursor, Fill, Gradient, Padding, Parent, Rectangle, Row,
    Size, Text, Widget,
};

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

thread_local! {
    // Weak entries keep transient tray/device controls from retaining UI state forever.
    static INTERACTIONS: RefCell<HashMap<String, Weak<Cell<Interaction>>>> = RefCell::default();
}

fn interaction(key: String) -> Rc<Cell<Interaction>> {
    INTERACTIONS.with_borrow_mut(|states| {
        states.retain(|_, state| state.strong_count() > 0);
        if let Some(state) = states.get(&key).and_then(Weak::upgrade) {
            return state;
        }
        let state = Rc::new(Cell::new(Interaction::default()));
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

    pub fn compact_label_width(label: &str, theme: &Theme) -> f32 {
        let width = measured_label_width(&label_text(label, theme));
        width + design::button::COMPACT_PADDING.left + design::button::COMPACT_PADDING.right
    }

    pub fn label_width(&self) -> f32 {
        measured_label_width(&label_text(self.label.as_str(), self.theme))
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
        let state = interaction(self.key.clone());
        if self.disabled {
            state.set(Interaction::default());
        }
        let (fill, foreground, border) = self.colors(state.get());
        let horizontal_padding = self.padding.left + self.padding.right;
        let content = self.content.unwrap_or_else(|| {
            let icon = |glyph| icon_glyph(glyph, foreground, design::ICON_SIZE);
            let mut children: Vec<Box<dyn Widget>> = Vec::new();
            if let Some(glyph) = self.icon {
                children.push(Box::new(icon(glyph)));
            }
            if !self.label.is_empty() {
                let label = label_text(self.label, self.theme).color(foreground);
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
        let mut surface = Rectangle::new()
            .width(width)
            .height(self.height)
            .padding(self.padding)
            .fill(fill)
            .border(design::BORDER_WIDTH, border)
            .radius(self.theme.radius.normal)
            .clip()
            .align_child(Center, Center)
            .child(Row::new(vec![content]).align(Center));
        if self.disabled {
            // Consume clicks, rather than allowing them to reach an enclosing action.
            return surface.cursor(Cursor::Default).on_click(|_| {});
        }
        let hover = state.clone();
        let press = state.clone();
        surface = surface
            .cursor(Cursor::Pointer)
            .on_hover(move |inside| {
                let mut value = hover.get();
                value.hovered = inside;
                if !inside {
                    value.pressed = false;
                }
                hover.set(value);
            })
            .on_drag(move |_| {
                let mut value = press.get();
                value.pressed = value.hovered;
                press.set(value);
            })
            .on_click(move |button| {
                let mut value = state.get();
                value.pressed = false;
                state.set(value);
                if let Some(handler) = &self.on_click {
                    handler(button);
                }
            });
        surface
    }

    fn colors(&self, interaction: Interaction) -> (Fill, Color, Color) {
        let theme = self.theme;
        let amount = if self.disabled {
            0.0
        } else if interaction.pressed {
            design::button::PRESSED_TINT
        } else if interaction.hovered {
            design::button::HOVER_TINT
        } else {
            0.0
        };
        if self.selected {
            let alpha = design::button::SELECTED_ALPHA + (255.0 * amount).round() as u8;
            let fill = Gradient::linear(
                0.0,
                [
                    (0.0, faded(theme.accent, alpha)),
                    (1.0, faded(theme.accent, 0)),
                ],
            );
            return (fill.into(), theme.accent, theme.accent);
        }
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
        (fill.into(), foreground, Color::TRANSPARENT)
    }
}

fn label_text(label: impl Into<String>, theme: &Theme) -> Text {
    Text::new(label)
        .font(&theme.font)
        .size(design::typography::BODY_SIZE)
        .weight(design::typography::BODY_WEIGHT)
}

fn measured_label_width(label: &Text) -> f32 {
    let Size::Fixed(width) = label.width() else {
        unreachable!("unwrapped button labels have measured widths");
    };
    width
}

fn tint(base: Color, foreground: Color, amount: f32) -> Color {
    if base.alpha() == 0 {
        return Color::rgba(
            foreground.red(),
            foreground.green(),
            foreground.blue(),
            (255.0 * amount).round() as u8,
        );
    }
    let mix = |base: u8, foreground: u8| {
        (base as f32 + (foreground as f32 - base as f32) * amount).round() as u8
    };
    Color::rgba(
        mix(base.red(), foreground.red()),
        mix(base.green(), foreground.green()),
        mix(base.blue(), foreground.blue()),
        base.alpha(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::test_theme as theme;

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
                let (actual_fill, actual_foreground, border) = button.colors(interaction);
                assert!(matches!(actual_fill, Fill::Color(color) if color == expected_fill));
                assert_eq!(
                    (actual_foreground, border),
                    (foreground, Color::TRANSPARENT)
                );
            }
        }
    }

    #[test]
    fn selected_gradient_stays_visible_when_disabled() {
        let theme = theme();
        let button = Button::new("selected", "Button", &theme).selected(true);
        let accent_stop = |button: &Button<'_>, interaction| {
            let (fill, foreground, border) = button.colors(interaction);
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
    fn keys_preserve_mounted_state_without_retaining_unmounted_controls() {
        let first = interaction("one".into());
        first.set(Interaction {
            hovered: true,
            pressed: false,
        });
        assert!(interaction("one".into()).get().hovered);
        assert!(!interaction("two".into()).get().hovered);
        drop(first);
        assert!(!interaction("one".into()).get().hovered);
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
        let button = Button::new("compact", label, &theme).compact().build();
        assert_eq!(
            button.width(),
            Size::Fixed(Button::compact_label_width(label, &theme))
        );
        assert_eq!(button.height(), Size::Fixed(design::button::COMPACT_HEIGHT));
        let Size::Fixed(label_height) = label_text(label, &theme).height() else {
            panic!("expected intrinsic label height");
        };
        let padding = design::button::COMPACT_PADDING;
        assert!(label_height + padding.top + padding.bottom <= design::button::COMPACT_HEIGHT);
    }

    #[test]
    fn disabling_a_button_clears_held_interaction() {
        let theme = theme();
        let state = interaction("disabled".into());
        state.set(Interaction {
            hovered: true,
            pressed: true,
        });
        let _button = Button::new("disabled", "Disabled", &theme)
            .disabled(true)
            .build();
        assert!(!state.get().hovered);
        assert!(!state.get().pressed);
    }
}
