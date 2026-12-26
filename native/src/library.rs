use std::{cell::RefCell, rc::Rc, sync::Arc};

use nsh_core::{
    LiveRegion,
    element::{after_render, desktop},
    prelude::*,
};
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
    controls::{Panel, focus_ref},
    copy::CopyFlow,
    design::{Design, Palette, Reading, system_design},
    editor::Editor,
    prompt_list,
    return_point::{Viewport, nearest},
    workbench,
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

/// Keep only identities and scroll geometry across the modal lifetime.
/// The old cell refs cease to be valid when authorization remounts the page.
struct Origin {
    target: Option<ElementRef>,
    row: Option<(usize, Vec<SharedString>)>,
    viewport: Viewport,
}

#[derive(Clone, Copy)]
pub struct Resume {
    pub index: Option<usize>,
    pub viewport: Viewport,
}

pub struct Session {
    pub panel: Panel,
    pub copy: Rc<CopyFlow>,
    pub editor: Rc<Editor>,
    pub new_button: ElementRef,
    pub details: Signal<Option<usize>>,
    pub viewport: Stored<Viewport>,
    pub resume: Stored<Option<Resume>>,
    origin: RefCell<Option<Origin>>,
    pub folders: Vec<Folder>,
    view: RefCell<LibraryView>,
    surface: Surface,
}

impl Session {
    pub fn refresh(&self, user_action: bool) {
        self.reload(user_action, None);
    }

    pub fn modal_active(&self) -> bool {
        self.details.get().is_some() || self.copy.active() || self.editor.active()
    }

    pub fn create(&self) {
        if self.modal_active() {
            return;
        }
        self.origin.replace(Some(Origin {
            target: Some(self.new_button),
            row: None,
            viewport: self.viewport.get(),
        }));
        let folder = self.view.borrow().active_folder().map(str::to_owned);
        self.editor.create(folder);
    }

    pub fn edit(&self, index: usize, ids: Vec<SharedString>, target: ElementRef) {
        let id = ids[index].to_string();
        self.origin.replace(Some(Origin {
            target: Some(target),
            row: Some((index, ids)),
            viewport: self.viewport.get(),
        }));
        self.editor.open(id);
    }

    fn finish_edit(&self, changed: bool) {
        let Some(origin) = self.origin.take() else {
            return;
        };
        if !changed && let Some(target) = origin.target {
            after_render(move || target.focus());
            return;
        }
        self.reload(false, Some(origin));
    }

    fn reload(&self, user_action: bool, origin: Option<Origin>) {
        self.details.set(None);
        let resume = self.resume;
        let new_button = self.new_button;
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
                        if let Screen::Ready { page, .. } = &result {
                            if let Some(origin) = origin {
                                let index = origin.row.and_then(|(index, ids)| {
                                    nearest(
                                        &ids,
                                        index,
                                        page.items.iter().map(|item| item.id.as_str()),
                                    )
                                });
                                if let Some(index) = index {
                                    selected.set(Some(page.items[index].id.clone()));
                                } else {
                                    after_render(move || new_button.focus());
                                }
                                if !page.items.is_empty() {
                                    resume.replace(Some(Resume {
                                        index,
                                        viewport: origin.viewport,
                                    }));
                                }
                            }
                            if selected.with_untracked(|id| {
                                id.as_ref()
                                    .is_some_and(|id| !page.items.iter().any(|row| &row.id == id))
                            }) {
                                selected.set(None);
                            }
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
        window.on_close_press(move |_| surface.quit());
        desktop::on_quit_request(move || surface.quit());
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
            let panel = Panel {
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
            };
            let live = Rc::new(Session {
                copy: CopyFlow::new(panel.clone()),
                editor: Editor::new(
                    panel.clone(),
                    Rc::new(move |changed| {
                        if let Some(live) = session.get_untracked() {
                            live.finish_edit(changed);
                        }
                    }),
                ),
                new_button: focus_ref(),
                details: signal(None),
                viewport: stored(Viewport::default()),
                resume: stored(None),
                origin: RefCell::default(),
                panel,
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
                    live.copy.revoke();
                    if let Some(origin) = live.origin.borrow_mut().as_mut() {
                        origin.target = None;
                    }
                    live.editor.revoke();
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
    pub fn quit(self) {
        if let Some(session) = self.session.get_untracked()
            && session.editor.active()
        {
            session.editor.request_quit();
        } else {
            desktop::quit();
        }
    }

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
                    self.session
                        .get()
                        .expect("a loaded page belongs to a session"),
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
