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
    pub stacked: bool,
}

fn density_padding(design: Design) -> f32 {
    if design.compact {
        8.
    } else if design.comfortable {
        16.
    } else {
        12.
    }
}

fn line_block(points: f32, design: Design) -> f32 {
    (points * design.scale / 4.).ceil() * 4.
}

fn list_row(design: Design, stacked: bool) -> f32 {
    // Title + summary. A folded row reserves a button and one bottom inset.
    let text = line_block(24. + 20., design) + density_padding(design);
    if stacked {
        text + super::actions::BUTTON + 4.
    } else {
        text
    }
}

fn grid_band(design: Design) -> f32 {
    // The footer also carries a type name, which can outgrow the icons.
    // The two four-unit gutters are inside the virtualized band.
    let preview = line_block(24. + 20., design) + density_padding(design);
    let footer = line_block(20., design).max(super::actions::BUTTON);
    preview + footer + 8.
}

impl Geometry {
    pub fn new(layout: Layout, design: Design, width: f32) -> Self {
        match layout {
            Layout::List => {
                let stacked = width > 0. && width < 400. * design.scale;
                Self {
                    layout,
                    columns: 1,
                    height: list_row(design, stacked),
                    stacked,
                }
            }
            Layout::Grid => Self {
                layout,
                columns: ((width / (280. * design.scale)).floor() as usize).clamp(1, 5),
                height: grid_band(design),
                stacked: true,
            },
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
    pub(super) fn layout(self) -> Option<Layout> {
        self.current.map(|(geometry, _)| geometry.layout)
    }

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
        let mut offset = match self.previous {
            Some((back, saved)) if back == next && (expected - view.offset).abs() < 1. => saved,
            _ => {
                let line = view.offset / from.height;
                let anchor = line.floor() as usize * from.columns;
                ((anchor / next.columns) as f32 + line.fract()) * next.height
            }
        };
        // Even an exact round trip can have a new keyboard cursor. Preserve
        // it if visible, but never chase a selection the user scrolled past.
        if let Some(i) = focus
            && from.reveal(view, i) == view.offset
        {
            offset = next.reveal(Viewport { offset, ..view }, i);
        }
        let extent = count.div_ceil(next.columns) as f32 * next.height;
        let offset = offset.clamp(0., (extent - view.height).max(0.));
        self.previous = Some((from, view.offset));
        self.current = Some((next, offset));
        offset
    }
}

#[test]
fn enlarging_a_narrow_list_reserves_the_action_band_without_changing_arrow_keys() {
    let design = Design {
        colors: crate::design::Palette {
            sheet: 0xffffff,
            rail: 0xeeeeee,
            ink: 0,
            muted: 0x444444,
            accent: 0x0000ff,
            line: 0x888888,
        },
        scale: 2.,
        enlarged: true,
        compact: false,
        comfortable: false,
        reduced_motion: true,
    };
    let wide = Geometry::new(Layout::List, design, 936.);
    let narrow = Geometry::new(Layout::List, design, 536.);
    assert!(narrow.height > wide.height);
    assert_eq!(narrow.destination("ArrowRight", 4, 24, (3, 5)), None);
    assert_eq!(narrow.destination("ArrowDown", 4, 24, (3, 5)), Some(5));
    let mut position = Position::default();
    let view = Viewport {
        height: 352.,
        offset: 327.,
    };
    position.switch(wide, view, 25, Some(5));
    let offset = position.switch(narrow, view, 25, Some(5));
    let resized = Viewport { offset, ..view };
    assert_eq!(narrow.reveal(resized, 5), offset);
    assert_eq!(position.switch(wide, resized, 25, Some(5)), view.offset);
}
