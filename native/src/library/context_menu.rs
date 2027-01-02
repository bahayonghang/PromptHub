pub(super) mod duplicate;

use std::{cell::Cell, rc::Rc, sync::LazyLock};

use nsh_core::{
    element::{after_render, desktop, on_key_with},
    keymap::{Key, Keystroke, Modifiers},
    prelude::*,
};
use prompthub_core::{
    commands::prompt::prompt_trash_at,
    error::{AppError, ErrorCode},
    state::AuthorizationSnapshot,
};
use prompthub_native::routes::modal_keys;

use super::{
    Load, Origin, Session,
    organize::{Goal, TargetScope},
};
use crate::{
    controls::{focus_ref, track_focus},
    editor::TrashReceipt,
    prompt_list::Layout,
    return_point::Invoker,
};

crate::catalog!(
    ContextMenuWords,
    "context_menu",
    menu_label,
    open,
    view_info,
    copy_prompt,
    favorite,
    unfavorite,
    duplicate,
    move_to_folder,
    add_tags,
    set_classification,
    move_to_trash,
    batch_move_to_folder => valid_count,
    batch_add_tags => valid_count,
    batch_set_classification => valid_count,
    batch_move_to_trash => valid_count,
    batch_restore => valid_count,
    batch_permanent_delete => valid_count,
    trash_failed,
    duplicate_created => valid_title,
    duplicate_out_of_view => valid_title,
    open_duplicate,
    close_notice,
);

fn valid_title(template: &str) -> bool {
    template.matches("{title}").count() == 1 && template.matches(['{', '}']).count() == 2
}

fn valid_count(template: &str) -> bool {
    template.matches("{count}").count() == 1 && template.matches(['{', '}']).count() == 2
}

impl ContextMenuWords {
    pub(super) fn created_message(&self, title: &str) -> String {
        self.duplicate_created.replace("{title}", title)
    }

    pub(super) fn out_of_view_message(&self, title: &str) -> String {
        self.duplicate_out_of_view.replace("{title}", title)
    }

    pub(super) fn batch_move_label(&self, count: usize) -> String {
        self.batch_move_to_folder
            .replace("{count}", &count.to_string())
    }

    pub(super) fn batch_tags_label(&self, count: usize) -> String {
        self.batch_add_tags.replace("{count}", &count.to_string())
    }

    pub(super) fn batch_classification_label(&self, count: usize) -> String {
        self.batch_set_classification
            .replace("{count}", &count.to_string())
    }

    pub(super) fn batch_trash_label(&self, count: usize) -> String {
        self.batch_move_to_trash
            .replace("{count}", &count.to_string())
    }

    pub(super) fn batch_restore_label(&self, count: usize) -> String {
        self.batch_restore.replace("{count}", &count.to_string())
    }

    pub(super) fn batch_permanent_delete_label(&self, count: usize) -> String {
        self.batch_permanent_delete
            .replace("{count}", &count.to_string())
    }
}

const MENU_MARGIN: f32 = 8.;
const MENU_MIN_WIDTH: f32 = 216.;
const MENU_MAX_WIDTH: f32 = 320.;
const MENU_ITEM_HEIGHT: f32 = 34.;
const MENU_DIVIDER_HEIGHT: f32 = 9.;
const MENU_PADDING: f32 = 8.;

#[derive(Clone)]
pub(crate) enum MenuEntry {
    Item(MenuItem),
    Divider,
}

#[derive(Clone)]
pub(crate) struct MenuItem {
    pub(crate) test_id: SharedString,
    pub(crate) label: SharedString,
    pub(crate) disabled: bool,
    pub(crate) action: Rc<dyn Fn()>,
}

pub(crate) struct PromptMenuTarget {
    pub(crate) index: usize,
    pub(crate) id: SharedString,
    pub(crate) title: SharedString,
    pub(crate) revision: i64,
    pub(crate) favorite: bool,
    pub(crate) locked: bool,
    pub(crate) in_trash: bool,
    pub(crate) agents: Vec<String>,
    pub(crate) models: Vec<String>,
    pub(crate) ids: Vec<SharedString>,
    pub(crate) target: ElementRef,
}

pub(crate) struct MenuPresentation {
    pub(crate) label: SharedString,
    pub(crate) entries: Vec<MenuEntry>,
    pub(crate) anchor: Point<Points>,
    pub(crate) origin: Origin,
    pub(crate) auth: AuthorizationSnapshot,
    pub(crate) target_id: SharedString,
    pub(crate) in_trash: bool,
    pub(crate) batch_checked: bool,
    pub(crate) layout: Layout,
    pub(crate) pane_width: f32,
    pub(crate) scale: f32,
}

struct OpenMenu {
    serial: u64,
    label: SharedString,
    entries: Vec<MenuEntry>,
    item_refs: Vec<ElementRef>,
    enabled: Vec<bool>,
    active: Signal<Option<usize>>,
    anchor: Point<Points>,
    measured_size: Signal<Size<Points>>,
    origin: Origin,
    auth: AuthorizationSnapshot,
    target_id: SharedString,
    in_trash: bool,
    batch_checked: bool,
    layout: Layout,
    pane_width: f32,
}

pub(crate) struct ContextMenuState {
    entry: Signal<Option<Rc<OpenMenu>>>,
    viewport: Signal<Size<Points>>,
    serial: Cell<u64>,
    open_ticket: Cell<u64>,
}

impl ContextMenuState {
    pub(crate) fn new() -> Self {
        let initial_viewport = desktop::current_window()
            .state()
            .map_or_else(window, |state| state.content_bounds.size);
        Self {
            entry: signal_with(None, SignalEquals::Never),
            viewport: signal(initial_viewport),
            serial: Cell::new(0),
            open_ticket: Cell::new(0),
        }
    }

    pub(crate) fn open(&self) -> bool {
        self.entry.with(Option::is_some)
    }

    fn is_current(&self, serial: u64) -> bool {
        self.entry
            .with_untracked(|entry| entry.as_ref().is_some_and(|item| item.serial == serial))
    }

    pub(crate) fn begin_open(&self) -> u64 {
        let next = self.open_ticket.get().wrapping_add(1);
        self.open_ticket.set(next);
        next
    }

    fn is_pending_open(&self, ticket: u64) -> bool {
        self.open_ticket.get() == ticket
    }

    pub(crate) fn cancel_pending_open(&self) {
        self.begin_open();
    }

    pub(crate) fn dismiss_without_focus(&self) -> Option<Origin> {
        self.cancel_pending_open();
        let current = self.entry.get_untracked();
        if current.is_some() {
            self.entry.set(None);
        }
        current.map(|menu| menu.origin.clone())
    }

    pub(crate) fn set_viewport(&self, next: Size<Points>) -> Option<Origin> {
        if next.width.0 <= 0. || next.height.0 <= 0. {
            return None;
        }
        let prev = self.viewport.get_untracked();
        let changed = prev.width.0 > 0.
            && prev.height.0 > 0.
            && ((prev.width.0 - next.width.0).abs() > 1.
                || (prev.height.0 - next.height.0).abs() > 1.);
        if prev.width.0 != next.width.0 || prev.height.0 != next.height.0 {
            self.viewport.set(next);
        }
        if changed {
            self.dismiss_without_focus()
        } else {
            None
        }
    }

    pub(crate) fn present(&self, menu: MenuPresentation) {
        let serial = self.serial.get().wrapping_add(1);
        self.serial.set(serial);
        let mut item_refs = Vec::new();
        let mut enabled = Vec::new();
        let mut dividers = 0usize;
        for entry in &menu.entries {
            match entry {
                MenuEntry::Item(item) => {
                    item_refs.push(focus_ref());
                    enabled.push(!item.disabled);
                }
                MenuEntry::Divider => dividers += 1,
            }
        }
        let first_enabled = enabled.iter().position(|&ok| ok);
        let estimate = estimate_menu_size(item_refs.len(), dividers, menu.scale);
        let first_ref = first_enabled.map(|idx| item_refs[idx]);
        self.entry.set(Some(Rc::new(OpenMenu {
            serial,
            label: menu.label,
            entries: menu.entries,
            item_refs,
            enabled,
            active: signal(first_enabled),
            anchor: menu.anchor,
            measured_size: signal(estimate),
            origin: menu.origin,
            auth: menu.auth,
            target_id: menu.target_id,
            in_trash: menu.in_trash,
            batch_checked: menu.batch_checked,
            layout: menu.layout,
            pane_width: menu.pane_width,
        })));
        if let Some(target) = first_ref {
            after_render(move || target.focus());
        }
    }
}

pub(crate) fn estimate_menu_size(items: usize, dividers: usize, scale: f32) -> Size<Points> {
    let factor = scale.max(1.);
    size(
        px(MENU_MIN_WIDTH * factor),
        px(MENU_PADDING
            + items as f32 * MENU_ITEM_HEIGHT * factor
            + dividers as f32 * MENU_DIVIDER_HEIGHT),
    )
}

pub(crate) fn clamp_position(
    anchor: Point<Points>,
    menu: Size<Points>,
    viewport: Size<Points>,
    margin: f32,
) -> Point<Points> {
    let max_x = (viewport.width.0 - menu.width.0 - margin).max(margin);
    let max_y = (viewport.height.0 - menu.height.0 - margin).max(margin);
    let x = if viewport.width.0 <= 0. {
        anchor.x.0.max(margin)
    } else {
        anchor.x.0.clamp(margin, max_x)
    };
    let y = if viewport.height.0 <= 0. {
        anchor.y.0.max(margin)
    } else {
        anchor.y.0.clamp(margin, max_y)
    };
    point(px(x), px(y))
}

fn next_enabled(enabled: &[bool], current: Option<usize>, forward: bool) -> Option<usize> {
    let len = enabled.len();
    if len == 0 || !enabled.iter().any(|&ok| ok) {
        return None;
    }
    let start = match current {
        Some(idx) if idx < len => {
            if forward {
                (idx + 1) % len
            } else {
                (idx + len - 1) % len
            }
        }
        _ if forward => 0,
        _ => len - 1,
    };
    for step in 0..len {
        let candidate = if forward {
            (start + step) % len
        } else {
            (start + len - step) % len
        };
        if enabled[candidate] {
            return Some(candidate);
        }
    }
    None
}

fn menu_keys() -> KeyCapture {
    static KEYS: LazyLock<KeyCapture> = LazyLock::new(|| {
        KeyCapture::keys(
            [
                Key::Up,
                Key::Down,
                Key::Home,
                Key::End,
                Key::Enter,
                Key::Char(' '),
                Key::Escape,
            ]
            .map(|key| Keystroke {
                key,
                modifiers: Modifiers::default(),
            }),
        )
    });
    KEYS.clone()
}

impl Session {
    pub(crate) fn context_menu_words(&self) -> &'static ContextMenuWords {
        ContextMenuWords::for_tag(self.panel.language.get())
    }

    pub(crate) fn dismiss_context_menu(&self, restore_focus: bool) {
        let Some(origin) = self.context_menu.dismiss_without_focus() else {
            return;
        };
        if restore_focus {
            self.restore_origin(origin);
        }
    }

    pub(crate) fn restore_origin(&self, origin: Origin) {
        if !self.visible.get() || self.panel.host.covers_content() || self.modal_active() {
            return;
        }
        if let Some(Invoker::Control(button)) = origin.target
            && button.node().is_some()
        {
            after_render(move || {
                if button.node().is_some() {
                    button.focus_in_place();
                }
            });
            return;
        }
        if let Some((index, ids)) = &origin.row {
            let next = self.surface.display.with_untracked(|screen| {
                let page = screen.results()?;
                crate::return_point::nearest(
                    ids,
                    *index,
                    page.items.iter().map(|item| item.id.as_str()),
                )
            });
            if let Some(index) = next {
                self.resume.replace(Some(super::Resume {
                    index: Some(index),
                    viewport: self.viewport.get(),
                }));
                self.surface.display.update(|_| {});
                return;
            }
        }
        self.restore_target(self.empty_focus_target());
    }

    fn can_open_prompt_menu(&self, target: &PromptMenuTarget) -> Option<AuthorizationSnapshot> {
        if !self.visible.get()
            || self.panel.host.covers_content()
            || !untracked(|| self.panel.host.active())
            || self.composing()
            || self.pending.get_untracked()
            || self.favorite_pending()
            || self.copy.active()
            || self.modal_active()
            || self.published_in_trash() != target.in_trash
        {
            return None;
        }
        let auth = self.page_authorization.get()?;
        if self.panel.state.authorization_snapshot().ok() != Some(auth) {
            self.revoke_page();
            return None;
        }
        let matches = self.surface.display.with_untracked(|screen| {
            screen
                .results()
                .and_then(|page| page.items.get(target.index))
                .is_some_and(|row| row.id == target.id.as_str())
        });
        matches.then_some(auth)
    }

    pub(crate) fn open_prompt_menu(
        self: &Rc<Self>,
        target: PromptMenuTarget,
        anchor: Point<Points>,
    ) {
        self.context_menu.cancel_pending_open();
        let Some(auth) = self.can_open_prompt_menu(&target) else {
            return;
        };
        self.present_prompt_menu(target, anchor, auth);
    }

    pub(crate) fn open_prompt_menu_at_element(self: &Rc<Self>, target: PromptMenuTarget) {
        let Some(auth) = self.can_open_prompt_menu(&target) else {
            return;
        };
        let ticket = self.context_menu.begin_open();
        let measure_ref = target.target;
        let live = self.clone();
        self.panel.owner.run(|| {
            spawn(async move {
                let measured = measure_ref.measure().await;
                if !live.context_menu.is_pending_open(ticket) {
                    return;
                }
                let Some(current_auth) = live.can_open_prompt_menu(&target) else {
                    return;
                };
                if current_auth != auth {
                    live.revoke_page();
                    return;
                }
                let anchor = match measured {
                    Some(bounds) => point(
                        bounds.page.x,
                        px(bounds.page.y.0 + bounds.frame.size.height.0),
                    ),
                    None => point(px(MENU_MARGIN), px(MENU_MARGIN)),
                };
                live.present_prompt_menu(target, anchor, auth);
            });
        });
    }

    fn present_prompt_menu(
        self: &Rc<Self>,
        target: PromptMenuTarget,
        anchor: Point<Points>,
        auth: AuthorizationSnapshot,
    ) {
        let words = self.context_menu_words();
        let folders_ready = self
            .context
            .folders
            .value
            .with_untracked(|folders| matches!(folders, Load::Ready(_)));
        let viewport = self.viewport.get();
        let origin_for_menu = Origin {
            target: Some(Invoker::Control(target.target)),
            row: Some((target.index, target.ids.clone())),
            viewport,
        };
        let locked = target.locked;
        let in_trash = target.in_trash;
        let index = target.index;
        let id = target.id.clone();
        let title = target.title.clone();
        let revision = target.revision;
        let favorite = target.favorite;
        let agents = target.agents;
        let models = target.models;
        let ids = target.ids;
        let row_ref = target.target;
        let batch_checked =
            self.organize.batch.get_untracked() && self.organize.contains_untracked(id.as_str());
        let selected_count = self.organize.selected_count();
        let make_origin = move || Origin {
            target: Some(Invoker::Control(row_ref)),
            row: Some((index, ids.clone())),
            viewport,
        };

        let entries = if in_trash {
            if batch_checked {
                let restore_action = {
                    let live = self.clone();
                    Rc::new(move || live.begin_organization(Goal::Restore, row_ref))
                };
                let delete_action = {
                    let live = self.clone();
                    Rc::new(move || live.begin_organization(Goal::PermanentDelete, row_ref))
                };
                vec![
                    MenuEntry::Item(MenuItem {
                        test_id: "context-menu-batch-restore".into(),
                        label: words.batch_restore_label(selected_count).into(),
                        disabled: false,
                        action: restore_action,
                    }),
                    MenuEntry::Divider,
                    MenuEntry::Item(MenuItem {
                        test_id: "context-menu-batch-delete-permanent".into(),
                        label: words.batch_permanent_delete_label(selected_count).into(),
                        disabled: false,
                        action: delete_action,
                    }),
                ]
            } else {
                let trash_words = self.trash_words();
                let details_action = {
                    let live = self.clone();
                    let title = title.clone();
                    let make_origin = make_origin.clone();
                    Rc::new(move || {
                        if let Some((_, ids)) = make_origin().row {
                            live.open_trash_detail(index, ids, row_ref, title.clone());
                        }
                    })
                };
                let restore_action = {
                    let live = self.clone();
                    let id = id.clone();
                    let make_origin = make_origin.clone();
                    Rc::new(move || {
                        live.restore_trash_prompt(id.to_string(), auth, make_origin());
                    })
                };
                let delete_action = {
                    let live = self.clone();
                    let id = id.clone();
                    let title = title.clone();
                    let make_origin = make_origin.clone();
                    Rc::new(move || {
                        live.open_single_trash_delete(
                            id.to_string(),
                            title.clone(),
                            auth,
                            make_origin(),
                            row_ref,
                        );
                    })
                };
                vec![
                    MenuEntry::Item(MenuItem {
                        test_id: "context-menu-trash-details".into(),
                        label: trash_words.view_details.into(),
                        disabled: false,
                        action: details_action,
                    }),
                    MenuEntry::Item(MenuItem {
                        test_id: "context-menu-trash-restore".into(),
                        label: trash_words.restore.into(),
                        disabled: locked,
                        action: restore_action,
                    }),
                    MenuEntry::Divider,
                    MenuEntry::Item(MenuItem {
                        test_id: "context-menu-trash-delete".into(),
                        label: trash_words.permanent_delete.into(),
                        disabled: locked,
                        action: delete_action,
                    }),
                ]
            }
        } else if batch_checked {
            let move_action = {
                let live = self.clone();
                Rc::new(move || live.begin_organization(Goal::Move, row_ref))
            };
            let tags_action = {
                let live = self.clone();
                Rc::new(move || live.begin_organization(Goal::AddTags, row_ref))
            };
            let classification_action = {
                let live = self.clone();
                let make_origin = make_origin.clone();
                Rc::new(move || {
                    live.begin_organization_for(
                        Goal::SetClassification,
                        TargetScope::Batch {
                            origin: Some(make_origin()),
                        },
                        row_ref,
                    )
                })
            };
            let trash_action = {
                let live = self.clone();
                Rc::new(move || live.begin_organization(Goal::Delete, row_ref))
            };
            vec![
                MenuEntry::Item(MenuItem {
                    test_id: "context-menu-batch-move".into(),
                    label: words.batch_move_label(selected_count).into(),
                    disabled: !folders_ready,
                    action: move_action,
                }),
                MenuEntry::Item(MenuItem {
                    test_id: "context-menu-batch-tags".into(),
                    label: words.batch_tags_label(selected_count).into(),
                    disabled: false,
                    action: tags_action,
                }),
                MenuEntry::Item(MenuItem {
                    test_id: "context-menu-batch-classification".into(),
                    label: words.batch_classification_label(selected_count).into(),
                    disabled: false,
                    action: classification_action,
                }),
                MenuEntry::Divider,
                MenuEntry::Item(MenuItem {
                    test_id: "context-menu-batch-trash".into(),
                    label: words.batch_trash_label(selected_count).into(),
                    disabled: false,
                    action: trash_action,
                }),
            ]
        } else {
            let open_action = {
                let live = self.clone();
                let id = id.clone();
                let make_origin = make_origin.clone();
                Rc::new(move || {
                    let origin = make_origin();
                    if locked {
                        live.details.set(Some(id.clone()));
                    } else if let Some((_, ids)) = origin.row {
                        live.edit(index, ids, row_ref);
                    }
                })
            };
            let copy_action = {
                let live = self.clone();
                let id = id.clone();
                Rc::new(move || {
                    let origin_ref = if row_ref.node().is_some() {
                        row_ref
                    } else {
                        live.search_field
                    };
                    live.copy.start(id.clone(), false, origin_ref);
                })
            };
            let favorite_action = {
                let live = self.clone();
                let id = id.clone();
                let make_origin = make_origin.clone();
                Rc::new(move || {
                    live.surface.selected.set(Some(id.to_string()));
                    live.favorite(id.clone(), !favorite, false);
                    live.restore_origin(make_origin());
                })
            };
            let duplicate_action = {
                let live = self.clone();
                let id = id.clone();
                let title = title.clone();
                let make_origin = make_origin.clone();
                Rc::new(move || {
                    live.open_duplicate_dialog(
                        id.to_string(),
                        title.to_string(),
                        auth,
                        make_origin(),
                    );
                })
            };
            let move_action = {
                let live = self.clone();
                let id = id.clone();
                let title = title.clone();
                let make_origin = make_origin.clone();
                Rc::new(move || {
                    live.begin_organization_for(
                        Goal::Move,
                        TargetScope::Single {
                            id: id.to_string(),
                            title: title.clone(),
                            revision,
                            origin: make_origin(),
                            classification: None,
                        },
                        row_ref,
                    );
                })
            };
            let tags_action = {
                let live = self.clone();
                let id = id.clone();
                let title = title.clone();
                let make_origin = make_origin.clone();
                Rc::new(move || {
                    live.begin_organization_for(
                        Goal::AddTags,
                        TargetScope::Single {
                            id: id.to_string(),
                            title: title.clone(),
                            revision,
                            origin: make_origin(),
                            classification: None,
                        },
                        row_ref,
                    );
                })
            };
            let classification_action = {
                let live = self.clone();
                let id = id.clone();
                let title = title.clone();
                let agents = agents.clone();
                let models = models.clone();
                let make_origin = make_origin.clone();
                Rc::new(move || {
                    live.begin_organization_for(
                        Goal::SetClassification,
                        TargetScope::Single {
                            id: id.to_string(),
                            title: title.clone(),
                            revision,
                            origin: make_origin(),
                            classification: Some((agents.clone(), models.clone())),
                        },
                        row_ref,
                    );
                })
            };
            let trash_action = {
                let live = self.clone();
                let id = id.clone();
                let title = title.clone();
                let make_origin = make_origin.clone();
                Rc::new(move || {
                    live.trash_prompt(id.to_string(), title.to_string(), auth, make_origin());
                })
            };
            vec![
                MenuEntry::Item(MenuItem {
                    test_id: "context-menu-open".into(),
                    label: if locked { words.view_info } else { words.open }.into(),
                    disabled: false,
                    action: open_action,
                }),
                MenuEntry::Item(MenuItem {
                    test_id: "context-menu-copy".into(),
                    label: words.copy_prompt.into(),
                    disabled: locked,
                    action: copy_action,
                }),
                MenuEntry::Item(MenuItem {
                    test_id: "context-menu-favorite".into(),
                    label: if favorite {
                        words.unfavorite
                    } else {
                        words.favorite
                    }
                    .into(),
                    disabled: locked,
                    action: favorite_action,
                }),
                MenuEntry::Item(MenuItem {
                    test_id: "context-menu-duplicate".into(),
                    label: words.duplicate.into(),
                    disabled: locked,
                    action: duplicate_action,
                }),
                MenuEntry::Divider,
                MenuEntry::Item(MenuItem {
                    test_id: "context-menu-move".into(),
                    label: words.move_to_folder.into(),
                    disabled: locked || !folders_ready,
                    action: move_action,
                }),
                MenuEntry::Item(MenuItem {
                    test_id: "context-menu-tags".into(),
                    label: words.add_tags.into(),
                    disabled: locked,
                    action: tags_action,
                }),
                MenuEntry::Item(MenuItem {
                    test_id: "context-menu-classification".into(),
                    label: words.set_classification.into(),
                    disabled: locked,
                    action: classification_action,
                }),
                MenuEntry::Divider,
                MenuEntry::Item(MenuItem {
                    test_id: "context-menu-trash".into(),
                    label: words.move_to_trash.into(),
                    disabled: locked,
                    action: trash_action,
                }),
            ]
        };

        self.context_menu.present(MenuPresentation {
            label: words.menu_label.into(),
            entries,
            anchor,
            origin: origin_for_menu,
            auth,
            target_id: id,
            in_trash,
            batch_checked,
            layout: self.layout.get_untracked(),
            pane_width: self.pane_width.get_untracked(),
            scale: self.panel.design.get_untracked().scale,
        });
    }

    fn activate_menu_item(self: &Rc<Self>, menu: &Rc<OpenMenu>, item_index: usize) {
        if !self.context_menu.is_current(menu.serial) {
            return;
        }
        let Some(action) = menu
            .entries
            .iter()
            .filter_map(|entry| match entry {
                MenuEntry::Item(item) => Some(item),
                MenuEntry::Divider => None,
            })
            .nth(item_index)
            .filter(|item| !item.disabled)
            .map(|item| item.action.clone())
        else {
            return;
        };
        if !self.visible.get()
            || self.panel.host.covers_content()
            || !untracked(|| self.panel.host.active())
            || self.composing()
            || self.pending.get_untracked()
            || self.favorite_pending()
            || self.copy.active()
        {
            self.dismiss_context_menu(false);
            return;
        }
        let current_checked = self.organize.batch.get_untracked()
            && self.organize.contains_untracked(menu.target_id.as_str());
        if self.published_in_trash() != menu.in_trash || current_checked != menu.batch_checked {
            self.dismiss_context_menu(false);
            return;
        }
        if self.panel.state.authorization_snapshot().ok() != Some(menu.auth) {
            self.revoke_page();
            return;
        }
        self.context_menu.dismiss_without_focus();
        self.panel.owner.run(|| action());
    }

    fn trash_prompt(
        self: &Rc<Self>,
        id: String,
        title: String,
        auth: AuthorizationSnapshot,
        origin: Origin,
    ) {
        if !self.visible.get()
            || self.panel.host.covers_content()
            || !untracked(|| self.panel.host.active())
            || self.composing()
            || self.pending.get_untracked()
            || self.modal_active()
        {
            return;
        }
        if self.panel.state.authorization_snapshot().ok() != Some(auth) {
            self.revoke_page();
            return;
        }
        let live = self.clone();
        let state = self.panel.state.clone();
        self.panel.submit(async move {
            let trash_id = id.clone();
            let result = blocking(move || prompt_trash_at(trash_id, auth, &state))
                .await
                .unwrap_or_else(|_| Err(AppError::internal("Prompt trash worker stopped")));
            batch(|| {
                let mut trashed = false;
                let mut revoked = false;
                let mut failed = false;
                let delivered = live.panel.state.publish_if_current(auth, || match result {
                    Ok(()) => trashed = true,
                    Err(error)
                        if matches!(error.code, ErrorCode::Unauthorized | ErrorCode::Locked) =>
                    {
                        revoked = true;
                    }
                    Err(_) => failed = true,
                });
                if !matches!(delivered, Ok(true)) || revoked {
                    if live.page_authorization.get() == Some(auth) {
                        live.revoke_page();
                    }
                } else if trashed {
                    live.show_trash_toast(TrashReceipt {
                        id,
                        title,
                        authorization: auth,
                    });
                    live.context.counts.refresh(&live.panel);
                    live.reload(false, Some(origin));
                } else if failed {
                    live.restore_origin(origin);
                    live.show_trash_error_notice(auth);
                }
            });
        });
    }

    pub(crate) fn context_menu_overlay(self: &Rc<Self>) -> AnyElement {
        let host = self.panel.host;
        let host_live = self.clone();
        effect(move || {
            if !host.active() {
                host_live.dismiss_context_menu(false);
            }
        });
        let focus_live = self.clone();
        desktop::current_window().on_focus_change(move |focused| {
            if !focused {
                focus_live.dismiss_context_menu(false);
            }
        });
        let layout_signal = self.layout;
        let width_signal = self.pane_width;
        let layout_live = self.clone();
        effect(move || {
            let current_layout = layout_signal.get();
            let current_width = width_signal.get();
            let mismatch = layout_live.context_menu.entry.with_untracked(|entry| {
                entry.as_ref().is_some_and(|menu| {
                    menu.layout != current_layout || (menu.pane_width - current_width).abs() > 1.
                })
            });
            if mismatch {
                layout_live.dismiss_context_menu(true);
            }
        });

        let live = self.clone();
        dynamic(move || {
            let menu = live.context_menu.entry.get()?;
            let design = live.panel.design;
            let viewport = live.context_menu.viewport;
            let anchor = menu.anchor;
            let measured = menu.measured_size;
            let position = computed(move || {
                clamp_position(anchor, measured.get(), viewport.get(), MENU_MARGIN)
            });

            if host.active() {
                let escape_live = live.clone();
                on_key_with("escape", modal_keys(), move |_| {
                    escape_live.dismiss_context_menu(true);
                });
            }

            let handle_key = {
                let live = live.clone();
                let menu = menu.clone();
                Rc::new(move |event: &KeyEvent| {
                    if !event.default_prevented || event.is_composing || event.repeat {
                        return;
                    }
                    match event.key.as_str() {
                        "Escape" => {
                            live.dismiss_context_menu(true);
                        }
                        "ArrowDown" => {
                            if let Some(next) =
                                next_enabled(&menu.enabled, menu.active.get_untracked(), true)
                            {
                                menu.active.set(Some(next));
                                menu.item_refs[next].focus();
                            }
                        }
                        "ArrowUp" => {
                            if let Some(prev) =
                                next_enabled(&menu.enabled, menu.active.get_untracked(), false)
                            {
                                menu.active.set(Some(prev));
                                menu.item_refs[prev].focus();
                            }
                        }
                        "Home" => {
                            if let Some(first) = menu.enabled.iter().position(|&ok| ok) {
                                menu.active.set(Some(first));
                                menu.item_refs[first].focus();
                            }
                        }
                        "End" => {
                            if let Some(last) = menu.enabled.iter().rposition(|&ok| ok) {
                                menu.active.set(Some(last));
                                menu.item_refs[last].focus();
                            }
                        }
                        "Enter" | " " => {
                            if let Some(current) = menu.active.get_untracked() {
                                live.activate_menu_item(&menu, current);
                            }
                        }
                        _ => {}
                    }
                })
            };

            let backdrop_press = live.clone();
            let backdrop_context = live.clone();
            let backdrop = view()
                .test_id("context-menu-backdrop")
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .right(px(0.))
                .bottom(px(0.))
                .on_press_down(move |_: &PressEvent| backdrop_press.dismiss_context_menu(true))
                .on_context_menu(move |_: &ContextMenuEvent| {
                    backdrop_context.dismiss_context_menu(true)
                });

            let mut item_idx = 0usize;
            let mut rows = Vec::with_capacity(menu.entries.len());
            for (entry_idx, entry) in menu.entries.iter().enumerate() {
                match entry {
                    MenuEntry::Divider => {
                        rows.push(
                            view()
                                .key(format!("divider-{entry_idx}"))
                                .accessible(false)
                                .h(px(1.))
                                .my_1()
                                .mx_2()
                                .bg(move || rgb(design.get().colors.line))
                                .into_element(),
                        );
                    }
                    MenuEntry::Item(item) => {
                        let idx = item_idx;
                        item_idx += 1;
                        let item_ref = menu.item_refs[idx];
                        let disabled = item.disabled;
                        let focused_flag = track_focus(item_ref);
                        let active_signal = menu.active;
                        let is_active =
                            computed(move || !disabled && active_signal.get() == Some(idx));
                        let key_handler = handle_key.clone();
                        let press_live = live.clone();
                        let press_menu = menu.clone();
                        let on_focus_active = menu.active;
                        let mut node = view()
                            .key(format!("item-{}", item.test_id))
                            .test_id(&item.test_id)
                            .element_ref(&item_ref)
                            .accessible(true)
                            .role(AccessibilityRole::Menuitem)
                            .label(item.label.clone())
                            .accessibility_state(AccessibilityState {
                                disabled,
                                ..Default::default()
                            })
                            .focusable(!disabled)
                            .disabled(disabled)
                            .px_3()
                            .py_2()
                            .min_h(move || px(MENU_ITEM_HEIGHT * design.get().scale.max(1.)))
                            .flex_row()
                            .items_center()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(AdaptiveColor::TRANSPARENT)
                            .text_color(move || {
                                let c = design.get().colors;
                                rgb(if disabled { c.muted } else { c.ink })
                            })
                            .text_sm();
                        if !disabled {
                            node = node
                                .on_focus(move || {
                                    let _ = focused_flag.get();
                                    on_focus_active.set(Some(idx));
                                })
                                .capture_keys(menu_keys())
                                .on_key_down(move |event: &KeyEvent| key_handler(event))
                                .on_press(move || press_live.activate_menu_item(&press_menu, idx))
                                .style_when(is_active, |s| {
                                    s.bg(move || {
                                        let c = design.get().colors;
                                        rgb(if c.high_contrast() {
                                            c.sheet
                                        } else {
                                            c.hover()
                                        })
                                    })
                                    .border_color(move || {
                                        let c = design.get().colors;
                                        if c.high_contrast() {
                                            rgb(c.edge()).into()
                                        } else {
                                            AdaptiveColor::TRANSPARENT
                                        }
                                    })
                                })
                                .hover(|s| {
                                    s.bg(move || {
                                        let c = design.get().colors;
                                        rgb(if c.high_contrast() {
                                            c.sheet
                                        } else {
                                            c.hover()
                                        })
                                    })
                                })
                                .focus_visible(|s| {
                                    s.outline(px(2.))
                                        .outline_offset(px(-2.))
                                        .outline_color(move || rgb(design.get().colors.focus()))
                                });
                        }
                        rows.push(
                            node.child(text(item.label.clone()).truncate())
                                .into_element(),
                        );
                    }
                }
            }

            let panel_key_handler = handle_key.clone();
            let panel = crate::design::overlay(design)
                .key(format!("context-menu-{}", menu.serial))
                .test_id("context-menu")
                .role(AccessibilityRole::Menu)
                .label(menu.label.clone())
                .absolute()
                .left(move || position.get().x)
                .top(move || position.get().y)
                .min_w(move || px(MENU_MIN_WIDTH * design.get().scale.max(1.)))
                .max_w(move || px(MENU_MAX_WIDTH * design.get().scale.max(1.)))
                .p_1()
                .flex_col()
                .text_color(move || rgb(design.get().colors.ink))
                .capture_keys(menu_keys())
                .on_key_down(move |event: &KeyEvent| panel_key_handler(event))
                .on_layout(move |bounds: &Bounds<Points>| {
                    let next = bounds.size;
                    if next.width.0 <= 0. || next.height.0 <= 0. {
                        return;
                    }
                    let prev = measured.get_untracked();
                    if (prev.width.0 - next.width.0).abs() > 0.5
                        || (prev.height.0 - next.height.0).abs() > 0.5
                    {
                        measured.set(next);
                    }
                })
                .children(rows);

            Some(
                view()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .right(px(0.))
                    .bottom(px(0.))
                    .child(backdrop)
                    .child(panel)
                    .into_element(),
            )
        })
        .into_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_keeps_menu_inside_viewport_margins() {
        let menu = size(px(220.), px(300.));
        let viewport = size(px(1200.), px(800.));

        assert_eq!(
            clamp_position(point(px(100.), px(120.)), menu, viewport, 8.),
            point(px(100.), px(120.))
        );
        assert_eq!(
            clamp_position(point(px(1180.), px(780.)), menu, viewport, 8.),
            point(px(972.), px(492.))
        );
        assert_eq!(
            clamp_position(point(px(-20.), px(-10.)), menu, viewport, 8.),
            point(px(8.), px(8.))
        );
        assert_eq!(
            clamp_position(
                point(px(50.), px(50.)),
                size(px(400.), px(500.)),
                size(px(300.), px(300.)),
                8.
            ),
            point(px(8.), px(8.))
        );
    }

    #[test]
    fn next_enabled_skips_disabled_items_and_wraps() {
        let enabled = [true, false, false, true, false];
        assert_eq!(next_enabled(&enabled, Some(0), true), Some(3));
        assert_eq!(next_enabled(&enabled, Some(3), true), Some(0));
        assert_eq!(next_enabled(&enabled, Some(0), false), Some(3));
        assert_eq!(next_enabled(&enabled, Some(3), false), Some(0));
        assert_eq!(next_enabled(&[false, false], Some(0), true), None);
    }

    #[test]
    fn batch_menu_labels_substitute_count_across_all_locales() {
        for tag in ["en", "zh", "zh-TW", "ja", "de", "es", "fr"] {
            let words = ContextMenuWords::for_tag(tag);
            for rendered in [
                words.batch_move_label(3),
                words.batch_tags_label(3),
                words.batch_classification_label(3),
                words.batch_trash_label(3),
                words.batch_restore_label(3),
                words.batch_permanent_delete_label(3),
            ] {
                assert!(rendered.contains('3'), "{tag}: {rendered}");
                assert!(!rendered.contains("{count}"), "{tag}: {rendered}");
            }
        }
        let tw = ContextMenuWords::for_tag("zh-TW");
        assert!(tw.duplicate.contains("副本"));
        assert!(tw.created_message("X").contains("副本"));
    }
}
