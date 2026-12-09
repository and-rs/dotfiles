use std::{collections::HashMap, time::Duration};

use amane::{Keyboard, LayerWindow, Rectangle};

use super::transition::{Sample, Transition};
use crate::theme::Theme;

/// A separate presentation state for each output. Closing retains the last
/// content until it is no longer visible, not until the feature stops using it.
pub struct Reveals<T> {
    outputs: HashMap<String, Reveal<T>>,
}

struct Reveal<T> {
    content: T,
    transition: Transition,
}

pub struct Frame<T> {
    pub content: T,
    transition: Sample,
    open: bool,
}

impl<T> Frame<T> {
    pub fn surface(&self, theme: &Theme, surface: Rectangle) -> Rectangle {
        let progress = self.transition.progress;
        let opacity = progress * progress * (3.0 - 2.0 * progress);
        self.transition.over(theme, surface.opacity(opacity))
    }

    pub fn window(&self, window: LayerWindow) -> LayerWindow {
        if self.open {
            window
        } else {
            window.keyboard(Keyboard::None).click_through()
        }
    }
}

impl<T> Default for Reveals<T> {
    fn default() -> Self {
        Self {
            outputs: HashMap::new(),
        }
    }
}

impl<T: Clone> Reveals<T> {
    pub fn frame(
        &mut self,
        output: &str,
        content: Option<T>,
        duration: Duration,
    ) -> Option<Frame<T>> {
        let open = content.is_some();
        let slot = if let Some(slot) = self.outputs.get_mut(output) {
            if let Some(content) = content {
                slot.content = content;
            }
            slot
        } else {
            self.outputs.entry(output.into()).or_insert(Reveal {
                content: content?,
                transition: Transition::default(),
            })
        };

        let transition = slot.transition.advance(open, duration);
        if !open && transition.progress == 0.0 {
            self.outputs.remove(output);
            return None;
        }
        Some(Frame {
            content: slot.content.clone(),
            transition,
            open,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_keeps_the_last_content_but_reopening_is_interactive() {
        let mut reveals = Reveals::default();
        let duration = Duration::from_secs(60);
        assert!(
            reveals
                .frame("one", Some("first"), Duration::ZERO)
                .unwrap()
                .open
        );
        let exiting = reveals.frame("one", None, duration).unwrap();
        assert!(!exiting.open);
        assert_eq!(exiting.content, "first");
        let reopening = reveals.frame("one", Some("next"), duration).unwrap();
        assert!(reopening.open);
        assert_eq!(reopening.content, "next");
    }

    #[test]
    fn outputs_are_independent() {
        let mut reveals = Reveals::default();
        reveals.frame("one", Some(1), Duration::ZERO).unwrap();
        assert!(reveals.frame("two", None, Duration::ZERO).is_none());
        reveals.frame("two", Some(2), Duration::ZERO).unwrap();
        assert!(reveals.frame("one", None, Duration::ZERO).is_none());
        let exiting = reveals.frame("two", None, Duration::from_secs(60)).unwrap();
        assert_eq!(exiting.content, 2);
    }

    #[test]
    fn zero_duration_opens_and_closes_without_intermediate_frames() {
        let mut reveals = Reveals::default();
        let opened = reveals.frame("one", Some(()), Duration::ZERO).unwrap();
        assert_eq!(opened.transition.progress, 1.0);
        assert!(reveals.frame("one", None, Duration::ZERO).is_none());
    }
}
