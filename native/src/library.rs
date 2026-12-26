use std::{cell::RefCell, rc::Rc, sync::Arc};

use nsh_core::{LiveRegion, element::desktop, prelude::*};
use prompthub_core::{error::AppError, models::PromptPage, state::AppState};
use prompthub_native::{
    locale::LibraryText,
    publication::LibraryView,
    routes::{self, FocusTarget},
    startup,
};

use crate::design::{Design, Palette, system_design};

pub struct Library;

enum Screen {
    Loading,
    Failed(AppError),
    Ready { page: PromptPage, refreshed: bool },
}

struct Session {
    state: Arc<AppState>,
    view: RefCell<LibraryView>,
    display: Signal<Screen>,
}

impl Session {
    fn refresh(&self, user_action: bool) {
        let display = self.display;
        let (request, query) = match self.view.borrow_mut().request(&self.state) {
            Ok(request) => request,
            Err(error) => return display.set(Screen::Failed(error)),
        };
        display.set(Screen::Loading);
        let state = self.state.clone();
        spawn(async move {
            let worker = state.clone();
            let page =
                blocking(move || prompthub_core::commands::prompt::prompt_search(query, &worker))
                    .await
                    .unwrap_or_else(|_| Err(AppError::internal("Library worker stopped")));
            let result = match page {
                Ok(page) => Screen::Ready {
                    page,
                    refreshed: user_action,
                },
                Err(error) => Screen::Failed(error),
            };
            // Run bindings only after the admission mutex has been released.
            batch(|| {
                if let Err(error) = request.publish(&state, || display.set(result)) {
                    display.set(Screen::Failed(error));
                }
            });
        });
    }
}

impl Component for Library {
    type Props = ();
    type Event = NoEvent;

    fn view(_: (), _: Scope<NoEvent>) -> impl IntoElement {
        let display = signal_with(Screen::Loading, SignalEquals::Never);
        let session = signal_with(None::<Rc<Session>>, SignalEquals::Never);
        let design = system_design();
        let launch = engine_context::<startup::Launch>().expect("host supplies the desktop claim");
        let window = desktop::current_window();
        // The component owner cancels both the subscription and pending UI deliveries.
        spawn(async move {
            let opened = blocking(move || {
                let desktop = launch.open()?;
                let changes = desktop.subscribe_authorization()?;
                Ok::<_, AppError>((desktop, changes))
            })
            .await
            .unwrap_or_else(|_| Err(AppError::internal("Startup worker stopped")));
            let (desktop, mut changes) = match opened {
                Ok(opened) => opened,
                Err(error) => return display.set(Screen::Failed(error)),
            };
            let mut activations = desktop.activations();
            spawn(async move {
                while activations.changed().await.is_ok() {
                    window.focus();
                }
            });
            let live = Rc::new(Session {
                state: desktop.state.clone(),
                view: RefCell::default(),
                display,
            });
            session.set(Some(live.clone()));
            live.refresh(false);
            while changes.changed().await.is_ok() {
                // Remove visual and accessibility nodes together, even if lock and
                // unlock were coalesced by the watcher into one notification.
                live.view.borrow_mut().invalidate();
                live.refresh(false);
            }
        });
        dynamic(move || {
            let copy = LibraryText::for_tag(locale_settings().languages.first().as_str());
            let theme = design.get();
            let route =
                routes::resolve("library", None).expect("the launch destination is registered");
            let colors = theme.colors;
            let toolbar = view()
                .flex_row()
                .items_center()
                .gap_3()
                .px_5()
                .py_3()
                .border_b(px(1.))
                .border_color(rgb(colors.line))
                .child(
                    text("PromptHub")
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(view().flex_1())
                .child(dynamic(move || {
                    let active = session.get();
                    match (route.first_action(active.is_some()), active) {
                        (FocusTarget::Refresh, Some(session)) => {
                            button(copy.refresh, copy.refresh_label, colors, move || {
                                session.refresh(true)
                            })
                        }
                        _ => view(),
                    }
                }))
                .child(button(copy.quit, copy.quit_label, colors, desktop::quit));
            let heading = view()
                .flex_col()
                .px_5()
                .py_4()
                .gap_2()
                .child(
                    text((route.title)(copy))
                        .role(AccessibilityRole::Header)
                        .text_size(px(20.))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(dynamic(move || {
                    display.with(|screen| status(screen, copy, colors))
                }));
            view()
                .size_full()
                .flex_col()
                .bg(rgb(colors.sheet))
                .text_color(rgb(colors.ink))
                .font_family("Segoe UI")
                .text_sm()
                .child(toolbar)
                .child(heading)
                .child(dynamic(move || {
                    display.with(|screen| content(screen, copy, theme))
                }))
        })
    }
}

fn button(
    caption: &'static str,
    label: &'static str,
    colors: Palette,
    press: impl Fn() + 'static,
) -> View {
    view()
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(label)
        .focusable(true)
        .on_press(press)
        .px_3()
        .py_2()
        .rounded(px(6.))
        .border_2()
        .border_color(rgb(colors.muted))
        .hover(|s| s.bg(rgb(colors.rail)))
        .focus_visible(|s| {
            s.outline(px(2.))
                .outline_offset(px(2.))
                .outline_color(rgb(colors.accent))
                .bg(rgb(colors.rail))
        })
        .active(|s| s.bg(rgb(colors.rail)))
        .child(
            text(caption)
                .text_color(rgb(colors.accent))
                .font_weight(FontWeight::SEMIBOLD),
        )
}

fn status(screen: &Screen, copy: &LibraryText, colors: Palette) -> AnyElement {
    let message = match screen {
        Screen::Loading => copy.loading.to_owned(),
        Screen::Failed(error) => {
            format!("{} · {}: {}", copy.failed, error.code_str(), error.message)
        }
        Screen::Ready { page, .. } if page.items.is_empty() => copy.empty.to_owned(),
        Screen::Ready { page, .. } => copy.page_range(
            u64::from(page.offset) + 1,
            u64::from(page.offset) + page.items.len() as u64,
            page.total,
        ),
    };
    let mut summary = view()
        .gap_2()
        .text_color(rgb(colors.muted))
        .child(text(message).accessibility_live_region(|| LiveRegion::Polite));
    if matches!(
        screen,
        Screen::Ready {
            refreshed: true,
            ..
        }
    ) {
        summary =
            summary.child(text(copy.refreshed).accessibility_live_region(|| LiveRegion::Polite));
    }
    summary.into_element()
}

fn content(screen: &Screen, copy: &LibraryText, design: Design) -> AnyElement {
    let Screen::Ready { page, .. } = screen else {
        return view().into_element();
    };
    if page.items.is_empty() {
        return view().into_element();
    }
    let colors = design.colors;
    let heading = view().px_5().py_2().bg(rgb(colors.rail)).child(
        text(copy.titles)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(colors.muted)),
    );
    let rows = page.items.iter().map(|item| {
        let mut row = view()
            .key(item.id.clone())
            .gap_1()
            .px_5()
            .py_3()
            .border_b(px(1.))
            .border_color(rgb(colors.line));
        let title = if item.is_locked {
            copy.locked
        } else {
            &item.title
        };
        let title = SharedString::from(title.to_owned());
        let label = text(title.clone())
            .accessible(true)
            .role(AccessibilityRole::Text)
            .label(title)
            .font_weight(FontWeight::SEMIBOLD);
        row = row.child(if design.enlarged {
            label
        } else {
            label.truncate()
        });
        if !item.is_locked
            && let Some(description) = item.description.as_ref().filter(|d| !d.trim().is_empty())
        {
            let note = text(description.clone()).text_color(rgb(colors.muted));
            row = row.child(if design.enlarged {
                note
            } else {
                note.truncate()
            });
        }
        row
    });
    view()
        .flex_1()
        .child(heading)
        .child(scroll().flex_1().children(rows))
        .into_element()
}
