use amane::{Color, Column, Parent, Rectangle, Row, Text, Widget, children};

use crate::{
    components::{Button, button::icon_glyph},
    design,
    theme::Theme,
};

pub(super) fn compact_buttons<'a>(
    buttons: impl Iterator<Item = Button<'a>>,
    width: f32,
    gap: f32,
) -> Column {
    let mut widest = 0.0_f32;
    let buttons: Vec<_> = buttons
        .map(|button| -> Box<dyn Widget> {
            widest = widest.max(button.label_width());
            Box::new(button.build())
        })
        .collect();
    let needed = widest * buttons.len() as f32 + gap * buttons.len().saturating_sub(1) as f32;
    if width < needed {
        return Column::new(buttons).width(Parent).gap(gap);
    }
    Column::new(children![Row::new(buttons).width(Parent).gap(gap)]).width(Parent)
}

pub(super) fn icon(code: char, color: Color) -> Rectangle {
    icon_glyph(code, color, design::ICON_SIZE)
}

pub(super) fn headline(value: impl Into<String>, theme: &Theme) -> Text {
    theme
        .text(value)
        .size(design::typography::HEADLINE_SIZE)
        .weight(design::typography::HEADLINE_WEIGHT)
}

pub(super) fn supporting(value: impl Into<String>, theme: &Theme) -> Text {
    theme
        .text(value)
        .weight(design::typography::SUPPORTING_WEIGHT)
        .color(theme.surface4)
}

pub(super) fn paragraph(value: &str, theme: &Theme, width: f32, error: bool) -> Rectangle {
    let mut text = supporting(value, theme).wrap();
    if error {
        text = text.color(theme.destructive);
    }
    Rectangle::new()
        .width(Parent)
        .height(text.height_in(width))
        .child(text)
}
