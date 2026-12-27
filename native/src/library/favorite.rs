use std::{cell::Cell, rc::Rc, sync::LazyLock};

use nsh_core::{
    Checked, LiveRegion,
    canvas::{Path, svg_path},
    prelude::*,
};
use prompthub_core::{
    commands::prompt::prompt_favorite_at, models::SortField, services::prompt::FavoriteChange,
};

use super::{Origin, Resume, Screen, Session};
use crate::{
    controls::{action, focus_ref},
    design::Palette,
    prompt_list::Layout,
};

crate::catalog!(
    GridText, "grid", list, grid, add, remove, shortcut, unlock, failed
);

#[derive(Clone, PartialEq)]
struct Request {
    id: SharedString,
    favorite: bool,
    locked: bool,
}

enum Refresh {
    Kept,
    Query(Option<Origin>),
}

pub(super) struct Favorites {
    busy: Signal<bool>,
    failure: Signal<Option<Request>>,
    restore: Cell<bool>,
}

impl Favorites {
    pub fn new() -> Self {
        Self {
            busy: signal(false),
            failure: signal(None),
            restore: Cell::new(false),
        }
    }

    pub fn leave_page(&self) {
        self.restore.set(false);
        self.failure.set(None);
    }
}

impl Session {
    pub(crate) fn grid_words(&self) -> &'static GridText {
        GridText::for_tag(self.panel.language.get())
    }

    pub(crate) fn saving_favorite(&self) -> Signal<bool> {
        self.favorites.busy
    }

    pub(crate) fn favorite_pending(&self) -> bool {
        self.favorites.busy.get_untracked()
    }

    pub(crate) fn favorite(self: &Rc<Self>, id: SharedString, favorite: bool, locked: bool) {
        if !self.visible.get() || self.modal_active() || self.composing() || self.favorite_pending()
        {
            return;
        }
        let request = Request {
            id,
            favorite,
            locked,
        };
        if locked {
            return self.favorites.failure.set(Some(request));
        }
        let Ok(auth) = self.panel.state.authorization_snapshot() else {
            return self.favorites.failure.set(Some(request));
        };
        self.favorites.restore.set(true);
        self.favorites.failure.set(None);
        self.favorites.busy.set(true);
        let live = self.clone();
        let state = self.panel.state.clone();
        let id = request.id.to_string();
        self.panel.submit(async move {
            let result = blocking(move || prompt_favorite_at(&id, favorite, auth, &state)).await;
            batch(|| {
                live.favorites.busy.set(false);
                if !live.visible.get() {
                    return;
                }
                // The write belongs to the window, not the old search. A
                // new scope needs its own fresh page, not the old cursor.
                let mut reload = Refresh::Kept;
                let delivered = live.panel.state.publish_if_current(auth, || match result {
                    Ok(Ok(change)) => reload = live.apply_favorite(&request, change),
                    _ if live.favorites.restore.get() => live.favorites.failure.set(Some(request)),
                    _ => {}
                });
                // Do not take a new read permit under the authorization mutex.
                if matches!(delivered, Ok(true))
                    && let Refresh::Query(origin) = reload
                {
                    let pending = live.resume.get();
                    live.reload(false, origin);
                    live.resume.replace(pending);
                }
            });
        });
    }

    fn apply_favorite(&self, request: &Request, change: FavoriteChange) -> Refresh {
        self.context.favorite_count.set(Some(change.favorites));
        let mut search = self.search.borrow_mut();
        search.view.invalidate();
        if search.composing || self.debounce.borrow().is_some() {
            self.surface.display.set(Screen::Loading);
            return Refresh::Kept;
        }
        let query = search.view.query();
        let reorder = query.is_favorite.is_some()
            || query.sort_by.unwrap_or_default() == SortField::UpdatedAt;
        let display = self.surface.display;
        let viewport = self.viewport.get();
        let (ready, item, active) = display.with_untracked(|screen| {
            let Screen::Ready { page, .. } = screen else {
                return (false, None, None);
            };
            let index = |id: &str| page.items.iter().position(|row| row.id == id);
            let item = index(request.id.as_str());
            let selected = self
                .surface
                .selected
                .with_untracked(|s| s.as_deref().and_then(index));
            let active = selected.or(item.filter(|_| self.favorites.restore.get()));
            (true, item, active)
        });
        if !ready || reorder {
            let origin = active.map(|index| {
                let ids = display.with_untracked(|screen| {
                    let Screen::Ready { page, .. } = screen else {
                        unreachable!()
                    };
                    page.items
                        .iter()
                        .map(|item| item.id.clone().into())
                        .collect()
                });
                Origin {
                    target: None,
                    row: Some((index, ids)),
                    viewport,
                }
            });
            return Refresh::Query(origin);
        }
        if let Some(index) = item {
            self.resume.replace(Some(Resume {
                index: active,
                viewport,
            }));
            display.update(|screen| {
                let Screen::Ready { page, .. } = screen else {
                    unreachable!()
                };
                if let Some(active) = active {
                    self.surface
                        .selected
                        .set(Some(page.items[active].id.clone()));
                }
                let row = &mut page.items[index];
                row.is_favorite = request.favorite;
                row.updated_at = change.updated_at;
                row.current_version = change.current_version;
            });
        }
        Refresh::Kept
    }

    pub(super) fn favorite_status(self: &Rc<Self>, colors: Palette) -> AnyElement {
        let live = self.clone();
        let copy = self.surface.copy();
        let words = self.grid_words();
        dynamic(move || {
            let request = live.favorites.failure.get()?;
            let message = if request.locked {
                words.unlock
            } else {
                words.failed
            };
            let mut status = view()
                .flex_row()
                .items_center()
                .gap_2()
                .px_5()
                .py_1()
                .child(
                    text(message)
                        .test_id("favorite-error")
                        .flex_1()
                        .accessibility_live_region(|| LiveRegion::Polite),
                );
            if !request.locked {
                let retry = live.clone();
                status = status.child(
                    action(copy.retry, copy.retry, colors, move || {
                        retry.favorite(request.id.clone(), request.favorite, false);
                    })
                    .test_id("favorite-retry"),
                );
            }
            Some(status)
        })
        .into_element()
    }

    pub(crate) fn favorite_button(
        &self,
        id: &str,
        title: &str,
        favorite: bool,
        locked: bool,
        press: impl Fn() + 'static,
    ) -> View {
        static STAR: LazyLock<Path> = LazyLock::new(|| {
            svg_path(
                "M10 1.8 L12.6 7 L18.4 7.8 L14.2 12 L15.2 17.8 L10 15 L4.8 17.8 L5.8 12 L1.6 7.8 L7.4 7 Z",
            )
        });
        let colors = self.panel.design.get().colors;
        let words = self.grid_words();
        let label = if locked {
            words.unlock
        } else if favorite {
            words.remove
        } else {
            words.add
        };
        let busy = self.favorites.busy;
        let ink = rgb(if favorite {
            colors.accent
        } else {
            colors.muted
        });
        let star = Painter::new()
            .stroke_color(ink)
            .line_width(1.5)
            .stroke_path(&STAR);
        let star = if favorite {
            star.fill_color(ink)
                .fill_path(&STAR, nsh_core::canvas::FillRule::NonZero)
        } else {
            star
        };
        view()
            .test_id(&format!("prompt-favorite-{id}"))
            .element_ref(&focus_ref())
            .accessible(true)
            .role(AccessibilityRole::Button)
            .label(format!("{label}: {title}"))
            .accessibility_state(move || AccessibilityState {
                pressed: Some(if favorite {
                    Checked::True
                } else {
                    Checked::False
                }),
                busy: busy.get(),
                ..Default::default()
            })
            .focusable(true)
            .disabled(busy)
            .disabled_style(|s| s.bg(rgb(colors.well())))
            .on_press(press)
            .flex_none()
            .size(px(36.))
            .items_center()
            .justify_center()
            .rounded_full()
            .hover(|s| s.bg(rgb(colors.control())))
            .active(|s| s.bg(rgb(colors.rail)))
            .focus_visible(|s| {
                s.outline(px(2.))
                    .outline_offset(px(2.))
                    .outline_color(rgb(colors.accent))
            })
            .child(canvas(star).size(px(20.)))
    }

    pub(super) fn layouts(&self, colors: Palette) -> View {
        let words = self.grid_words();
        let mut group = view().flex_row().flex_none().gap_2();
        for (layout, id, label) in [
            (Layout::List, "layout-list", words.list),
            (Layout::Grid, "layout-grid", words.grid),
        ] {
            let mode = self.layout;
            let current = computed(move || mode.get() == layout);
            group =
                group.child(
                    view()
                        .test_id(id)
                        .element_ref(&focus_ref())
                        .focusable(true)
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label(label)
                        .accessibility_state(move || AccessibilityState {
                            selected: current.get(),
                            pressed: Some(if current.get() {
                                Checked::True
                            } else {
                                Checked::False
                            }),
                            ..Default::default()
                        })
                        .on_press(move || mode.set(layout))
                        .px_2()
                        .py_2()
                        .rounded_full()
                        .hover(|s| s.bg(rgb(colors.well())))
                        .active(|s| s.bg(rgb(colors.control())))
                        .focus_visible(|s| {
                            s.outline(px(2.))
                                .outline_offset(px(2.))
                                .outline_color(rgb(colors.accent))
                        })
                        .style_when(current, |s| {
                            s.bg(rgb(colors.rail)).text_color(rgb(colors.accent))
                        })
                        .child(text(label).style_when(current, |s| {
                            s.underline().font_weight(FontWeight::SEMIBOLD)
                        })),
                );
        }
        group
    }
}
