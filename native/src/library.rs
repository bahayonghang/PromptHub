use std::{cell::RefCell, rc::Rc, sync::Arc};

use nsh_core::{LiveRegion, element::desktop, prelude::*};
use prompthub_core::{
    commands::{folder::folder_list, prompt::prompt_search, settings::settings_get},
    error::AppError,
    models::{Folder, PromptPage, Settings},
};
use prompthub_native::{
    locale::{self, LibraryText},
    publication::LibraryView,
    startup,
};

use crate::{
    controls::Panel,
    design::{Design, Palette, Reading, system_design},
    prompt_list, workbench,
};

pub struct Library;

enum Screen {
    Loading,
    Failed(AppError),
    Ready { page: PromptPage, refreshed: bool },
}

/// Owned by the window, not by a particular route or list cell.
#[derive(Clone, Copy)]
pub struct Surface {
    pub session: Signal<Option<Rc<Session>>>,
    pub settings: Signal<Rc<Settings>>,
    pub design: Memo<Design>,
    pub language: Memo<&'static str>,
    display: Signal<Screen>,
    selected: Signal<Option<String>>,
}

pub struct Session {
    pub panel: Panel,
    pub folders: Vec<Folder>,
    view: RefCell<LibraryView>,
    surface: Surface,
}

impl Session {
    pub fn refresh(&self, user_action: bool) {
        let display = self.surface.display;
        let state = &self.panel.state;
        let (request, query) = match self.view.borrow_mut().request(state) {
            Ok(request) => request,
            Err(error) => return display.set(Screen::Failed(error)),
        };
        display.set(Screen::Loading);
        let state = state.clone();
        let selected = self.surface.selected;
        self.panel.owner.run(|| {
            spawn(async move {
                let worker = state.clone();
                let page = blocking(move || prompt_search(query, &worker))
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
                    if let Err(error) = request.publish(&state, || {
                        if let Screen::Ready { page, .. } = &result
                            && selected.with_untracked(|id| {
                                id.as_ref()
                                    .is_some_and(|id| !page.items.iter().any(|row| &row.id == id))
                            })
                        {
                            selected.set(None);
                        }
                        display.set(result);
                    }) {
                        display.set(Screen::Failed(error));
                    }
                });
            });
        });
    }

    pub fn active_folder(&self) -> Option<&Folder> {
        // Refresh starts synchronously when the scope changes.
        self.surface.display.with(|_| ());
        let view = self.view.borrow();
        let id = view.active_folder()?;
        self.folders.iter().find(|folder| folder.id == id)
    }

    pub fn filter(&self, id: Option<String>) {
        if self.view.borrow().active_folder() == id.as_deref() {
            return;
        }
        batch(|| {
            self.view.borrow_mut().folder(id);
            self.surface.selected.set(None);
            self.refresh(false);
        });
    }
}

impl Component for Library {
    type Props = ();
    type Event = NoEvent;

    fn view(_: (), _: Scope<NoEvent>) -> impl IntoElement {
        let display = signal_with(Screen::Loading, SignalEquals::Never);
        let session = signal_with(None::<Rc<Session>>, SignalEquals::Never);
        let settings = signal(Rc::new(Settings {
            language: locale_settings().languages.first().as_str().to_owned(),
            theme: "system".into(),
            ..Default::default()
        }));
        let language = computed(move || settings.with(|s| locale::normalize(&s.language)));
        let reading = signal(Reading::default());
        let design = system_design(settings, reading);
        let selected = signal(None::<String>);
        let surface = Surface {
            session,
            settings,
            language,
            design,
            selected,
            display,
        };
        let owner = Owner::current();
        let saving = signal(false);
        let maintenance_busy = signal(false);
        effect(move || {
            if let Some(live) = session.get() {
                live.view.borrow_mut().select(selected.get());
            }
        });
        let launch = engine_context::<startup::Launch>().expect("host supplies the desktop claim");
        let window = desktop::current_window();
        // The component owner cancels both the subscription and pending UI deliveries.
        spawn(async move {
            let opened = blocking(move || {
                let desktop = launch.open()?;
                let changes = desktop.subscribe_authorization()?;
                let saved = settings_get(&desktop)?;
                let folders = folder_list(&desktop)?;
                Ok::<_, AppError>((desktop, changes, saved, folders))
            })
            .await
            .unwrap_or_else(|_| Err(AppError::internal("Startup worker stopped")));
            let (desktop, mut changes, saved, folders) = match opened {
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
                panel: Panel {
                    owner,
                    state: desktop.state.clone(),
                    runtime: Arc::default(),
                    settings,
                    design,
                    language,
                    saving,
                    reading,
                    maintenance_busy,
                    data_recovery: true,
                },
                folders,
                view: RefCell::default(),
                surface,
            });
            batch(|| {
                settings.set(Rc::new(saved));
                session.set(Some(live.clone()));
                live.refresh(false);
            });
            while changes.changed().await.is_ok() {
                // Remove visual and accessibility nodes together, even if lock and
                // unlock were coalesced by the watcher into one notification.
                batch(|| {
                    live.view.borrow_mut().invalidate();
                    live.view.borrow_mut().select(None);
                    selected.set(None);
                    live.refresh(false);
                });
            }
        });
        workbench::mount(surface)
    }
}

impl Surface {
    pub fn copy(self) -> &'static LibraryText {
        LibraryText::for_tag(self.language.get())
    }

    pub fn summary(self, copy: &'static LibraryText, colors: Palette) -> impl IntoElement {
        dynamic(move || self.display.with(|screen| status(screen, copy, colors)))
    }

    pub fn rows(self) -> AnyElement {
        dynamic(move || {
            self.display.with(|screen| match screen {
                Screen::Ready { page, .. } if !page.items.is_empty() => prompt_list::content(
                    page,
                    self.design.get(),
                    self.language.get(),
                    self.selected,
                ),
                _ => view().into_element(),
            })
        })
        .into_element()
    }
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
        .flex_row()
        .flex_wrap()
        .gap_2()
        .tabular_nums()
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
