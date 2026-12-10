use std::{cell::Cell, collections::HashMap, time::Duration};

use amane::{Keyboard, LayerWindow, Rectangle, Stack, Widget};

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
        self.transition.reveal(theme, surface)
    }

    pub fn window(&self, window: LayerWindow) -> LayerWindow {
        if self.open {
            window
        } else {
            window.keyboard(Keyboard::None).click_through()
        }
    }

    pub fn child_duration(&self, duration: Duration) -> Duration {
        if self.open && self.transition.progress >= 1.0 {
            duration
        } else {
            Duration::ZERO
        }
    }

    pub fn render(
        &self,
        theme: &Theme,
        build: impl FnOnce(&T) -> Box<dyn Widget>,
    ) -> Box<dyn Widget> {
        let _input = self.with_input();
        let widget = build(&self.content);
        if self.transition.progress >= 1.0 {
            return widget;
        }
        let surface = Rectangle::new()
            .width(widget.width())
            .height(widget.height())
            .child(Stack::new(vec![widget]));
        Box::new(self.surface(theme, surface))
    }

    pub fn with_input(&self) -> impl Drop + use<T> {
        InputScope(INTERACTIVE.replace(self.open && interactive()))
    }
}

thread_local! {
    static INTERACTIVE: Cell<bool> = const { Cell::new(true) };
}

struct InputScope(bool);

impl Drop for InputScope {
    fn drop(&mut self) {
        INTERACTIVE.set(self.0);
    }
}

pub fn interactive() -> bool {
    INTERACTIVE.get()
}

pub fn without_input() -> impl Drop {
    InputScope(INTERACTIVE.replace(false))
}

/// Reveals only the current page. The enclosing surface handles the first mount.
pub struct Swap<K> {
    current: Option<K>,
    transition: Transition,
}

impl<K> Default for Swap<K> {
    fn default() -> Self {
        Self {
            current: None,
            transition: Transition::new(true),
        }
    }
}

impl<K: PartialEq> Swap<K> {
    pub fn frame(&mut self, key: K, duration: Duration) -> Frame<()> {
        if self
            .current
            .as_ref()
            .is_some_and(|previous| previous != &key)
        {
            self.transition = Transition::default();
        }
        self.current = Some(key);
        Frame {
            content: (),
            transition: self.transition.advance(true, duration),
            open: true,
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
        self.frame_by_key(output, content, duration, |_| ())
    }

    pub fn frame_by_key<K: PartialEq>(
        &mut self,
        output: &str,
        content: Option<T>,
        duration: Duration,
        key: impl Fn(&T) -> K,
    ) -> Option<Frame<T>> {
        let open = content.is_some();
        let slot = if let Some(slot) = self.outputs.get_mut(output) {
            if let Some(content) = content {
                if key(&content) != key(&slot.content) {
                    slot.transition = Transition::default();
                }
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

    #[test]
    fn swap_immediately_measures_only_the_current_page() {
        let theme = crate::theme::test_theme();
        let mut swap = Swap::default();
        let duration = Duration::from_secs(60);
        assert_eq!(swap.frame("tall", duration).transition.progress, 1.0);
        assert_eq!(swap.frame("tall", duration).transition.progress, 1.0);

        for (key, height) in [("short", 80.0), ("tall", 300.0), ("short", 80.0)] {
            let frame = swap.frame(key, duration);
            assert!(frame.transition.progress < 1.0);
            let page = frame.render(&theme, |_| {
                Box::new(Rectangle::new().width(amane::Parent).height(height))
            });
            assert_eq!(page.height(), amane::Size::Fixed(height));
        }
    }

    #[test]
    fn a_child_swap_settles_under_a_parent_reveal_without_replay() {
        let mut parent = Swap::default();
        let mut child = Swap::default();
        let duration = Duration::from_secs(60);
        parent.frame("bluetooth", duration);
        child.frame("root", duration);
        let entering = parent.frame("tray", duration);
        let menu = child.frame("menu", entering.child_duration(duration));
        assert_eq!(menu.transition.progress, 1.0);
        parent.frame("tray", Duration::ZERO);
        assert_eq!(child.frame("menu", duration).transition.progress, 1.0);
    }

    #[test]
    fn a_keyed_window_retains_only_the_latest_value_on_close() {
        let mut reveals = Reveals::default();
        let duration = Duration::from_secs(60);
        reveals.frame_by_key("one", Some((1, "tall")), Duration::ZERO, |&(id, _)| id);
        let replaced = reveals
            .frame_by_key("one", Some((2, "short")), duration, |&(id, _)| id)
            .unwrap();
        assert_eq!(replaced.content, (2, "short"));
        assert!(replaced.transition.progress < 1.0);
        reveals.frame_by_key("one", Some((2, "updated")), Duration::ZERO, |&(id, _)| id);
        let exiting = reveals.frame("one", None, duration).unwrap();
        assert_eq!(exiting.content, (2, "updated"));
        {
            let _exiting = exiting.with_input();
            let _nested = replaced.with_input();
            assert!(!interactive());
        }
        assert!(interactive());
    }
}
