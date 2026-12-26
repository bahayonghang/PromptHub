use crate::{design::Design, return_point::Viewport};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Layout {
    #[default]
    List,
    Grid,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Geometry {
    pub layout: Layout,
    pub columns: usize,
    pub height: f32,
}

impl Geometry {
    pub fn new(layout: Layout, design: Design, width: f32) -> Self {
        let row = super::row_height(design);
        let (columns, height) = match layout {
            Layout::List => (1, row),
            Layout::Grid => {
                // Title and summary above a fixed action band. Reserve room for
                // localized Details and Copy without taking it from the title.
                let columns = (width / (280. * design.scale)).floor() as usize;
                let actions = (20. * design.scale / 4.).ceil() * 4. + 24.;
                (columns.clamp(1, 5), row + actions)
            }
        };
        Self {
            layout,
            columns,
            height,
        }
    }

    pub fn grid(self) -> bool {
        self.layout == Layout::Grid
    }

    pub fn reveal(self, viewport: Viewport, index: usize) -> f32 {
        viewport.reveal(index / self.columns, self.height)
    }

    pub fn destination(
        self,
        key: &str,
        index: usize,
        end: usize,
        visible: (usize, usize),
    ) -> Option<usize> {
        let step = self.columns;
        let page = ((visible.1 / step - visible.0 / step).max(1)) * step;
        Some(match key {
            "ArrowUp" if index < step => index,
            "ArrowUp" => index - step,
            "ArrowDown" if index / step == end / step => index,
            "ArrowDown" => (index + step).min(end),
            "ArrowLeft" if self.grid() => index.saturating_sub(1),
            "ArrowRight" if self.grid() => (index + 1).min(end),
            "Home" => 0,
            "End" => end,
            "PageUp" => index.saturating_sub(page),
            "PageDown" => (index + page).min(end),
            _ => return None,
        })
    }
}

/// One page, in immutable result order. A row starts with its first card;
/// an odd list index or a clamped final grid band cannot be reconstructed
/// from the grid offset alone. Retain the inverse until the user scrolls.
#[derive(Clone, Copy, Default)]
pub(super) struct Position {
    previous: Option<(Geometry, f32)>,
    current: Option<(Geometry, f32)>,
}

impl Position {
    pub fn switch(
        &mut self,
        next: Geometry,
        view: Viewport,
        count: usize,
        focus: Option<usize>,
    ) -> f32 {
        let Some((from, expected)) = self.current else {
            let offset = focus.map_or(view.offset, |i| next.reveal(view, i));
            self.current = Some((next, offset));
            return offset;
        };
        let offset = match self.previous {
            Some((back, saved)) if back == next && (expected - view.offset).abs() < 1. => saved,
            _ => {
                let line = view.offset / from.height;
                let anchor = line.floor() as usize * from.columns;
                let mapped = ((anchor / next.columns) as f32 + line.fract()) * next.height;
                // Never jump to a selection the user already scrolled away from.
                // Keep a visible keyboard cursor in view when the grid is taller.
                match focus {
                    Some(i) if from.reveal(view, i) == view.offset => next.reveal(
                        Viewport {
                            offset: mapped,
                            ..view
                        },
                        i,
                    ),
                    _ => mapped,
                }
            }
        };
        let extent = count.div_ceil(next.columns) as f32 * next.height;
        let offset = offset.clamp(0., (extent - view.height).max(0.));
        self.previous = Some((from, view.offset));
        self.current = Some((next, offset));
        offset
    }
}
