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
    pub has_badges: bool,
    pub lines: (u32, u32),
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

pub(super) const GRID_GUTTER: f32 = 16.;

fn grid_band(design: Design, (title, preview): (u32, u32), has_badges: bool) -> f32 {
    // Reserve the same lines we let NSH draw and a four-unit gap.
    // When any prompt on the page carries Classification Badges, reserve one
    // compact badge row plus its four-unit gap so descriptions and aligned
    // usage/action footers never clip across columns or text scales.
    // The outer 16 units leave an eight-unit inset on each side of the band.
    let badges = if has_badges {
        line_block(20., design) + 4.
    } else {
        0.
    };
    let preview = line_block(title as f32 * 24. + preview as f32 * 20., design) + 4. + badges;
    let footer = line_block(20., design).max(super::actions::BUTTON);
    preview + footer + density_padding(design) + 12. + GRID_GUTTER
}

impl Geometry {
    pub fn new(layout: Layout, design: Design, width: f32, has_badges: bool) -> Self {
        match layout {
            Layout::List => {
                let stacked = width > 0. && width < 400. * design.scale;
                Self {
                    layout,
                    columns: 1,
                    height: list_row(design, stacked),
                    stacked,
                    has_badges,
                    lines: (1, 1),
                }
            }
            Layout::Grid => Self {
                layout,
                columns: ((width / (256. * design.scale + GRID_GUTTER)).floor() as usize)
                    .clamp(1, 4),
                height: grid_band(design, (2, 3), has_badges),
                lines: (2, 3),
                stacked: true,
                has_badges,
            },
        }
    }

    pub fn fit(mut self, design: Design, available: f32) -> Self {
        // A tall localized toolbar can leave less than one band at large
        // text sizes. Give up lines before reducing text or hiding actions.
        if self.grid() && available > 0. {
            for lines in [(2, 2), (1, 2), (1, 1)] {
                if self.height <= available {
                    break;
                }
                self.lines = lines;
                self.height = grid_band(design, lines, self.has_badges);
            }
        }
        self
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

/// Within this immutable page an index identifies the same prompt through
/// every reflow. Keep that index and the fraction scrolled into its band.
/// The first card of an intermediate band can be a different prompt.
#[derive(Clone, Copy, Default)]
pub(crate) struct Position {
    scale: f32,
    anchor: Option<(usize, f32)>,
    current: Option<(Geometry, f32)>,
}

impl Position {
    // Changing text size remounts the toolbar and list. Keep the previous
    // geometry only for that reflow of the same page. A fresh read, explicit
    // resume or navigation owns its own viewport and cursor.
    pub(super) fn remount(&mut self, scale: f32, resume: bool) -> bool {
        let zoom = self.current.is_some() && self.scale != scale && !resume;
        if !zoom {
            *self = Self::default();
        }
        self.scale = scale;
        zoom
    }

    pub(super) fn layout(self) -> Option<Layout> {
        self.current.map(|(geometry, _)| geometry.layout)
    }

    pub(super) fn switch(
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
        if (expected - view.offset).abs() >= 1. {
            self.anchor = None;
        }
        let (index, fraction) = *self.anchor.get_or_insert_with(|| {
            let line = view.offset / from.height;
            (line.floor() as usize * from.columns, line.fract())
        });
        let mut offset = ((index / next.columns) as f32 + fraction) * next.height;
        // Even an exact round trip can have a new keyboard cursor. Preserve
        // it if visible, but never chase a selection the user scrolled past.
        if let Some(i) = focus
            && from.reveal(view, i) == view.offset
        {
            offset = next.reveal(Viewport { offset, ..view }, i);
        }
        let extent = count.div_ceil(next.columns) as f32 * next.height;
        let offset = offset.clamp(0., (extent - view.height).max(0.));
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
    let wide = Geometry::new(Layout::List, design, 936., false);
    let narrow = Geometry::new(Layout::List, design, 536., false);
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
