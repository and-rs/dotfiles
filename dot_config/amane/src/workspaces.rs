use amane::{Button, Center, Padding, Rectangle, Row, Text, Widget, children};

use crate::{
    components::{Button as UiButton, Variant},
    design,
    minimap::Minimap,
    niri::{self, Niri},
    theme::{Theme, faded},
};

pub fn view(niri: &Niri, output: &str, theme: &Theme) -> Row {
    const SPACING: f32 = design::spacing::EXTRA_SMALL;

    if !niri.ready() {
        return Row::new(children![
            Text::new("niri unavailable")
                .font(&theme.font)
                .size(design::typography::BODY_SIZE)
                .color(faded(theme.fg, 140)),
        ]);
    }
    let mut buttons: Vec<Box<dyn Widget>> = Vec::new();
    for workspace in niri.workspaces_on(output) {
        let mut map = Minimap::default();
        if workspace.is_active {
            map = Minimap::layout(niri.windows_on(workspace.id), 180.0, 16.0);
        }
        let occupied = niri.windows_on(workspace.id).next().is_some();
        let foreground = if workspace.is_active || workspace.is_urgent {
            theme.accent
        } else if occupied {
            theme.fg
        } else {
            faded(theme.fg, 100)
        };
        let border = if workspace.is_focused || workspace.is_urgent {
            theme.accent
        } else if workspace.is_active {
            faded(theme.accent, 150)
        } else {
            theme.surface2
        };
        let mut content = children![
            Rectangle::new()
                .width(design::workspace::CONTENT_HEIGHT)
                .height(design::workspace::CONTENT_HEIGHT)
                .align_child(Center, Center)
                .child(
                    Text::new(workspace.idx.to_string())
                        .font(&theme.font)
                        .size(design::typography::BODY_SIZE)
                        .color(foreground),
                ),
        ];
        if map.width > 0.0 {
            content.push(Box::new(map.view(theme, 16.0)));
        }
        let content = Row::new(content).gap(SPACING).align(Center);
        let id = workspace.id;
        let button = UiButton::new(format!("workspace:{output}:{id}"), "", theme)
            .variant(Variant::Ghost)
            .selected(workspace.is_active)
            .height(design::workspace::HEIGHT)
            .content(content)
            .on_click(move |button| {
                if button == Button::Left {
                    niri::focus_workspace(id);
                }
            });
        let button = if workspace.is_active {
            button.padding(Padding {
                left: design::workspace::INSET,
                right: design::workspace::RIGHT_INSET,
                top: 0.0,
                bottom: 0.0,
            })
        } else {
            button.width(design::workspace::HEIGHT).padding(0.0)
        };
        buttons.push(Box::new(
            button.build().border(design::BORDER_WIDTH, border),
        ));
    }
    Row::new(buttons).gap(SPACING).align(Center)
}
