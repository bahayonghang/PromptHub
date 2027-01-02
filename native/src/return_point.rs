use crate::controls::FocusStop;
use nsh_core::{element::after_render, prelude::ElementRef};

#[derive(Clone, Copy)]
pub(crate) enum Invoker {
    Control(ElementRef),
    Mounted(FocusStop),
}

impl Invoker {
    pub(crate) fn restore(self, successor: ElementRef) {
        after_render(move || match self {
            Self::Control(target) if target.node().is_some() => target.focus(),
            Self::Mounted(stop) => stop.restore(successor),
            Self::Control(_) => successor.focus(),
        });
    }
}

/// Recover a row after a page re-sort. When the origin was deleted, prefer
/// its next neighbor over the previous one at the same distance.
pub fn nearest<'a>(
    before: &[impl AsRef<str>],
    index: usize,
    page: impl ExactSizeIterator<Item = &'a str> + Clone,
) -> Option<usize> {
    nearest_by(before, index, AsRef::as_ref, page)
}

pub(crate) fn nearest_by<'a, T>(
    before: &[T],
    index: usize,
    key: impl Fn(&T) -> &str,
    page: impl ExactSizeIterator<Item = &'a str> + Clone,
) -> Option<usize> {
    let end = page.len().checked_sub(1)?;
    nearest_surviving_by(before, index, key, page).or(Some(index.min(end)))
}

/// Recover the original Prompt ID or its closest surviving neighbor from
/// `before`. Returns `None` when none of the captured identities survive on
/// `page` so callers never focus a recycled or unrelated row.
pub(crate) fn nearest_surviving<'a>(
    before: &[impl AsRef<str>],
    index: usize,
    page: impl ExactSizeIterator<Item = &'a str> + Clone,
) -> Option<usize> {
    nearest_surviving_by(before, index, AsRef::as_ref, page)
}

pub(crate) fn nearest_surviving_by<'a, T>(
    before: &[T],
    index: usize,
    key: impl Fn(&T) -> &str,
    page: impl ExactSizeIterator<Item = &'a str> + Clone,
) -> Option<usize> {
    if page.len() == 0 {
        return None;
    }
    let position = |i: usize| {
        let id = key(before.get(i)?);
        page.clone().position(|candidate| candidate == id)
    };
    for distance in 0..before.len() {
        if let Some(found) = position(index + distance) {
            return Some(found);
        }
        if distance > 0
            && let Some(found) = index.checked_sub(distance).and_then(position)
        {
            return Some(found);
        }
    }
    None
}

#[derive(Clone, Copy, Default)]
pub struct Viewport {
    pub offset: f32,
    pub height: f32,
}

impl Viewport {
    pub fn reveal(self, index: usize, row_height: f32) -> f32 {
        let top = index as f32 * row_height;
        let bottom = top + row_height;
        self.offset.max(bottom - self.height).min(top)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_follows_identity_then_the_closest_original_neighbor() {
        let original = ["a", "b", "c", "d", "e"];
        let focus = |page: &[&str]| nearest(&original, 2, page.iter().copied());
        assert_eq!(focus(&["c", "a", "b", "d"]), Some(0));
        assert_eq!(focus(&["new", "a", "b", "d"]), Some(3));
        assert_eq!(focus(&["e", "b", "a"]), Some(1));
        assert_eq!(focus(&["a", "e"]), Some(1));
        assert_eq!(focus(&["replacement"]), Some(0));
        assert_eq!(focus(&[]), None);
    }

    #[test]
    fn nearest_surviving_never_falls_back_to_a_recycled_row() {
        let original = ["a", "b", "c"];
        let focus = |page: &[&str]| nearest_surviving(&original, 1, page.iter().copied());
        assert_eq!(focus(&["c", "b", "a"]), Some(1));
        assert_eq!(focus(&["a", "c"]), Some(1));
        assert_eq!(focus(&["a"]), Some(0));
        assert_eq!(focus(&["recycled"]), None);
        assert_eq!(focus(&[]), None);
    }

    #[test]
    fn preserve_fractional_offset_unless_the_target_has_moved_out_of_view() {
        let viewport = Viewport {
            offset: 250.5,
            height: 400.,
        };
        assert_eq!(viewport.reveal(6, 56.), 250.5);
        assert_eq!(viewport.reveal(4, 56.), 224.);
        assert_eq!(viewport.reveal(14, 56.), 440.);
        assert_eq!(viewport.reveal(0, 56.), 0.);
    }
}
