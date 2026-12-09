use std::{
    env,
    fs::File,
    hash::{BuildHasher, RandomState},
    path::PathBuf,
    sync::LazyLock,
    time::Duration,
};

use amane::{Animation, Parent, Rectangle, Stack, Widget, children};

use crate::{design, theme::Theme};

static SHADER: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".config")))?;
    let path = config.join("amane/src/components/transition.wgsl");
    File::open(&path).ok()?;
    Some(path)
});

struct Motion {
    animation: Animation,
    noise_offset: [f32; 2],
}

#[derive(Default)]
pub(crate) struct Transition {
    target: bool,
    motion: Option<Motion>,
}

impl Transition {
    pub(crate) fn new(target: bool) -> Self {
        Self {
            target,
            motion: None,
        }
    }

    pub(crate) fn advance(&mut self, target: bool, duration: Duration) -> Sample {
        let progress = f32::from(target);
        if duration.is_zero() {
            self.motion = None;
            self.target = target;
        } else if self.target != target {
            retarget(&mut self.motion, f32::from(self.target), progress, duration);
            self.target = target;
        }
        if let Some(motion) = &self.motion {
            let value = motion.animation.value();
            if value != progress {
                return Sample {
                    progress: value,
                    noise_offset: Some(motion.noise_offset),
                };
            }
            self.motion = None;
        }
        Sample {
            progress,
            noise_offset: None,
        }
    }
}

fn retarget(slot: &mut Option<Motion>, from: f32, to: f32, duration: Duration) {
    let mut motion = slot
        .take()
        .filter(|motion| motion.animation.value() != from)
        .unwrap_or_else(|| {
            let [x, y, ..] = RandomState::new().hash_one(0_u8).to_ne_bytes();
            Motion {
                animation: Animation::new(from).easing(design::transition::EASING),
                noise_offset: [f32::from(x), f32::from(y)],
            }
        });
    // Sample the old timing on reversal before setting the new duration.
    motion.animation.to(to);
    motion.animation = motion.animation.duration(duration);
    *slot = Some(motion);
}

pub(crate) struct Sample {
    pub(crate) progress: f32,
    noise_offset: Option<[f32; 2]>,
}

impl Sample {
    pub(crate) fn reveal(&self, theme: &Theme, surface: Rectangle) -> Rectangle {
        let progress = self.progress;
        let opacity = progress * progress * (3.0 - 2.0 * progress);
        self.over(theme, surface.opacity(opacity))
    }

    pub(super) fn over(&self, theme: &Theme, surface: Rectangle) -> Rectangle {
        if self.progress <= 0.0 || self.progress >= 1.0 || theme.transition_opacity == 0.0 {
            return surface;
        }
        let Some(([noise_x, noise_y], shader)) = self.noise_offset.zip(SHADER.as_ref()) else {
            return surface;
        };
        let accent = theme.accent;
        // The shader rounds its own corners to stay on Amane's direct draw path.
        let layer = Rectangle::new()
            .width(Parent)
            .height(Parent)
            .shader(shader)
            .shader_values(vec![
                [accent.red(), accent.green(), accent.blue(), accent.alpha()]
                    .map(|channel| f32::from(channel) / 255.0),
                [
                    self.progress,
                    theme.radius.normal,
                    f32::from(theme.transition_effect as u8),
                    theme.transition_opacity,
                ],
                [
                    design::transition::SOFT_VALUE_CELL_SIZE,
                    noise_x,
                    noise_y,
                    0.0,
                ],
            ]);
        Rectangle::new()
            .width(surface.width())
            .height(surface.height())
            .child(
                Stack::new(children![surface, layer])
                    .width(Parent)
                    .height(Parent),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_offset_survives_reversal_and_refreshes_after_settling() {
        let mut motion = None;
        let duration = Duration::from_secs(60);
        let marker = [-1.0; 2];
        retarget(&mut motion, 0.0, 1.0, duration);
        motion.as_mut().unwrap().noise_offset = marker;

        retarget(&mut motion, 1.0, 0.0, Duration::ZERO);
        assert_eq!(motion.as_ref().unwrap().noise_offset, marker);

        retarget(&mut motion, 0.0, 1.0, duration);
        assert_ne!(motion.unwrap().noise_offset, marker);
    }
}
