use std::rc::Rc;

use nsh_core::{
    LiveRegion,
    element::{after_render, modal, on_key_with},
    keymap::{Key, Keystroke},
    prelude::*,
};
use prompthub_core::{
    commands::prompt::{
        prompt_delete_permanent_at, prompt_empty_trash_at, prompt_restore_at, prompt_trash_get_at,
    },
    error::{AppError, ErrorCode},
    models::TrashPromptDetail,
    state::AuthorizationSnapshot,
};
use prompthub_native::routes::modal_keys;

use super::{Origin, Session, context::Load};
use crate::{
    controls::{dialog_button, focus_ref},
    design::{Palette, overlay},
    prompt_list,
    return_point::Invoker,
};

crate::catalog!(
    TrashWords,
    "trash",
    trash,
    empty_trash,
    empty_state,
    no_matches,
    deleted_at,
    short_deleted,
    view_details,
    row_help,
    detail_title,
    folder,
    no_folder,
    content,
    description,
    system_prompt,
    user_prompt,
    messages,
    no_content,
    unlock_detail,
    restore,
    permanent_delete,
    close,
    loading_detail,
    confirm_delete_one_title,
    confirm_delete_one_body,
    confirm_batch_delete_title,
    confirm_batch_delete_body => valid_count,
    confirm_empty_title,
    confirm_empty_body => valid_count,
    unlock_empty,
    unlock_item,
    restoring,
    deleting,
    changed,
    failed,
    cancel,
);

fn valid_count(template: &str) -> bool {
    template.matches(['{', '}']).count() == 2 && template.contains("{count}")
}

impl TrashWords {
    pub fn empty_warning(&self, count: u64) -> String {
        self.confirm_empty_body
            .replace("{count}", &count.to_string())
    }

    pub fn batch_delete_warning(&self, count: usize) -> String {
        self.confirm_batch_delete_body
            .replace("{count}", &count.to_string())
    }
}

enum DetailLoad {
    Loading,
    Failed(ErrorCode),
    Ready(Box<TrashPromptDetail>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DetailAction {
    Restore,
}

struct DetailSession {
    id: String,
    initial_title: SharedString,
    auth: AuthorizationSnapshot,
    origin: Origin,
    body: Signal<DetailLoad>,
    busy: Signal<Option<DetailAction>>,
    error: Signal<Option<ErrorCode>>,
}

enum ConfirmKind {
    Single {
        id: String,
        title: SharedString,
        origin: Origin,
    },
    EmptyTrash {
        count: u64,
    },
}

struct ConfirmSession {
    kind: ConfirmKind,
    auth: AuthorizationSnapshot,
    target: ElementRef,
    busy: Signal<bool>,
    error: Signal<Option<ErrorCode>>,
}

pub(crate) struct TrashState {
    detail: Signal<Option<Rc<DetailSession>>>,
    confirm: Signal<Option<Rc<ConfirmSession>>>,
}

impl TrashState {
    pub fn new() -> Self {
        Self {
            detail: signal_with(None, SignalEquals::Never),
            confirm: signal_with(None, SignalEquals::Never),
        }
    }

    pub fn open(&self) -> bool {
        self.detail.with(Option::is_some) || self.confirm.with(Option::is_some)
    }

    fn confirm_open(&self) -> bool {
        self.confirm.with(Option::is_some)
    }

    fn is_detail(&self, target: &Rc<DetailSession>) -> bool {
        self.detail
            .with_untracked(|current| current.as_ref().is_some_and(|c| Rc::ptr_eq(c, target)))
    }

    fn is_confirm(&self, target: &Rc<ConfirmSession>) -> bool {
        self.confirm
            .with_untracked(|current| current.as_ref().is_some_and(|c| Rc::ptr_eq(c, target)))
    }

    pub fn dismiss(&self) {
        self.confirm.set(None);
        self.detail.set(None);
    }
}

fn scroll_keys() -> KeyCapture {
    KeyCapture::keys(
        [
            Key::Up,
            Key::Down,
            Key::Home,
            Key::End,
            Key::PageUp,
            Key::PageDown,
        ]
        .map(|key| Keystroke {
            key,
            modifiers: Default::default(),
        }),
    )
}

fn detail_error_text(words: &TrashWords, code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::Unauthorized | ErrorCode::Locked => words.unlock_item,
        ErrorCode::NotFound | ErrorCode::Conflict => words.changed,
        _ => words.failed,
    }
}

fn confirm_error_text(words: &TrashWords, empty_trash: bool, code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::Unauthorized | ErrorCode::Locked if empty_trash => words.unlock_empty,
        ErrorCode::Unauthorized | ErrorCode::Locked => words.unlock_item,
        ErrorCode::NotFound | ErrorCode::Conflict => words.changed,
        _ => words.failed,
    }
}

fn read_only_section(label: &str, value: &str, colors: Palette) -> View {
    view()
        .flex_col()
        .gap_1()
        .child(
            text(label.to_owned())
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(colors.panel_caption(colors.muted))),
        )
        .child(
            view()
                .rounded(px(6.))
                .bg(rgb(colors.well()))
                .p_3()
                .child(text(value.to_owned()).text_sm()),
        )
}

impl Session {
    pub(crate) fn trash_words(&self) -> &'static TrashWords {
        TrashWords::for_tag(self.panel.language.get())
    }

    pub(crate) fn trash_count(&self) -> Option<u64> {
        self.context.counts.value.with(|value| match value {
            Load::Ready(counts) => Some(counts.trash),
            Load::Loading | Load::Failed => None,
        })
    }

    pub(crate) fn open_trash_detail(
        self: &Rc<Self>,
        index: usize,
        ids: Vec<SharedString>,
        target: ElementRef,
        title: SharedString,
    ) {
        if !self.visible.get()
            || self.panel.host.covers_content()
            || self.modal_active()
            || self.composing()
            || self.pending.get_untracked()
            || !self.published_in_trash()
        {
            return;
        }
        let Ok(auth) = self.panel.state.authorization_snapshot() else {
            self.revoke_page();
            return;
        };
        if self.page_authorization.get() != Some(auth) {
            self.revoke_page();
            return;
        }
        let id = ids[index].to_string();
        let req = self.panel.owner.run(|| {
            Rc::new(DetailSession {
                id: id.clone(),
                initial_title: title,
                auth,
                origin: Origin {
                    target: Some(Invoker::Control(target)),
                    row: Some((index, ids)),
                    viewport: self.viewport.get(),
                },
                body: signal_with(DetailLoad::Loading, SignalEquals::Never),
                busy: signal(None),
                error: signal(None),
            })
        });
        self.trash.detail.set(Some(req.clone()));
        let live = self.clone();
        let state = self.panel.state.clone();
        self.panel.owner.run(|| {
            spawn(async move {
                let worker = state.clone();
                let result = blocking(move || prompt_trash_get_at(id, auth, &worker))
                    .await
                    .unwrap_or_else(|_| Err(AppError::internal("Trash detail worker stopped")));
                batch(|| {
                    if !live.trash.is_detail(&req) {
                        return;
                    }
                    let admitted = live.panel.state.publish_if_current(auth, || match result {
                        Ok(detail) => req.body.set(DetailLoad::Ready(Box::new(detail))),
                        Err(error) => req.body.set(DetailLoad::Failed(error.code)),
                    });
                    if !matches!(admitted, Ok(true)) && live.page_authorization.get() == Some(auth)
                    {
                        live.revoke_page();
                    }
                });
            });
        });
    }

    pub(crate) fn open_empty_trash(&self, target: ElementRef) {
        if !self.visible.get()
            || self.panel.host.covers_content()
            || self.modal_active()
            || self.composing()
            || self.pending.get_untracked()
            || !self.in_trash()
        {
            return;
        }
        let count = self
            .context
            .counts
            .value
            .with_untracked(|value| match value {
                Load::Ready(counts) if counts.trash > 0 => Some(counts.trash),
                _ => None,
            });
        let Some(count) = count else {
            return;
        };
        let Ok(auth) = self.panel.state.authorization_snapshot() else {
            self.revoke_page();
            return;
        };
        if self.page_authorization.get() != Some(auth) {
            self.revoke_page();
            return;
        }
        let confirm = self.panel.owner.run(|| {
            Rc::new(ConfirmSession {
                kind: ConfirmKind::EmptyTrash { count },
                auth,
                target,
                busy: signal(false),
                error: signal(None),
            })
        });
        self.trash.confirm.set(Some(confirm));
    }

    fn close_trash_detail(&self) {
        if self.panel.host.covers_content() || self.trash.confirm_open() {
            return;
        }
        let Some(req) = self.trash.detail.get_untracked() else {
            return;
        };
        if req.busy.get_untracked().is_some() {
            return;
        }
        self.trash.detail.set(None);
        if let Some(target) = req.origin.target {
            target.restore(self.search_field);
        } else {
            self.restore_target(self.search_field);
        }
    }

    fn restore_trash_item(self: &Rc<Self>, req: Rc<DetailSession>) {
        if self.panel.host.covers_content()
            || self.trash.confirm_open()
            || req.busy.get_untracked().is_some()
            || !self.trash.is_detail(&req)
        {
            return;
        }
        let locked_or_unready = req.body.with_untracked(|body| match body {
            DetailLoad::Ready(detail) => detail.prompt.is_locked,
            DetailLoad::Loading | DetailLoad::Failed(_) => true,
        });
        if locked_or_unready {
            req.error.set(Some(ErrorCode::Unauthorized));
            return;
        }
        if self.panel.state.authorization_snapshot().ok() != Some(req.auth) {
            self.revoke_page();
            return;
        }
        req.busy.set(Some(DetailAction::Restore));
        req.error.set(None);
        let live = self.clone();
        let state = self.panel.state.clone();
        let id = req.id.clone();
        let auth = req.auth;
        self.panel.submit(async move {
            let result = blocking(move || prompt_restore_at(id, auth, &state))
                .await
                .unwrap_or_else(|_| Err(AppError::internal("Trash restore worker stopped")));
            batch(|| {
                if !live.trash.is_detail(&req) {
                    return;
                }
                req.busy.set(None);
                let mut restored_origin = None;
                let admitted = live.panel.state.publish_if_current(auth, || match result {
                    Ok(()) => {
                        live.trash.detail.set(None);
                        restored_origin = Some(Origin {
                            target: req.origin.target,
                            row: req.origin.row.clone(),
                            viewport: req.origin.viewport,
                        });
                    }
                    Err(error) => req.error.set(Some(error.code)),
                });
                if !matches!(admitted, Ok(true)) && live.page_authorization.get() == Some(auth) {
                    live.revoke_page();
                } else if let Some(origin) = restored_origin {
                    live.reload(false, Some(origin));
                    live.context.counts.refresh(&live.panel);
                }
            });
        });
    }

    fn request_single_delete(&self, req: &Rc<DetailSession>, target: ElementRef) {
        if self.panel.host.covers_content()
            || self.trash.confirm_open()
            || req.busy.get_untracked().is_some()
            || !self.trash.is_detail(req)
        {
            return;
        }
        let title = req.body.with_untracked(|body| match body {
            DetailLoad::Ready(detail) if !detail.prompt.is_locked => {
                Some(SharedString::from(detail.prompt.title.clone()))
            }
            _ => None,
        });
        let Some(title) = title else {
            req.error.set(Some(ErrorCode::Unauthorized));
            return;
        };
        if self.panel.state.authorization_snapshot().ok() != Some(req.auth) {
            self.revoke_page();
            return;
        }
        let confirm = self.panel.owner.run(|| {
            Rc::new(ConfirmSession {
                kind: ConfirmKind::Single {
                    id: req.id.clone(),
                    title,
                    origin: Origin {
                        target: req.origin.target,
                        row: req.origin.row.clone(),
                        viewport: req.origin.viewport,
                    },
                },
                auth: req.auth,
                target,
                busy: signal(false),
                error: signal(None),
            })
        });
        self.trash.confirm.set(Some(confirm));
    }

    pub(crate) fn restore_trash_prompt(
        self: &Rc<Self>,
        id: String,
        auth: AuthorizationSnapshot,
        origin: Origin,
    ) {
        if !self.visible.get()
            || self.panel.host.covers_content()
            || !untracked(|| self.panel.host.active())
            || self.modal_active()
            || self.composing()
            || self.pending.get_untracked()
            || !self.published_in_trash()
        {
            return;
        }
        if self.page_authorization.get() != Some(auth)
            || self.panel.state.authorization_snapshot().ok() != Some(auth)
        {
            self.revoke_page();
            return;
        }
        let live = self.clone();
        let state = self.panel.state.clone();
        self.panel.submit(async move {
            let result = blocking(move || prompt_restore_at(id, auth, &state))
                .await
                .unwrap_or_else(|_| Err(AppError::internal("Trash restore worker stopped")));
            batch(|| {
                let mut restored = false;
                let mut revoked = false;
                let mut failed = false;
                let admitted = live.panel.state.publish_if_current(auth, || match result {
                    Ok(()) => restored = true,
                    Err(error)
                        if matches!(error.code, ErrorCode::Unauthorized | ErrorCode::Locked) =>
                    {
                        revoked = true;
                    }
                    Err(_) => failed = true,
                });
                if !matches!(admitted, Ok(true)) || revoked {
                    if live.page_authorization.get() == Some(auth) {
                        live.revoke_page();
                    }
                } else if restored {
                    live.reload(false, Some(origin));
                    live.context.counts.refresh(&live.panel);
                } else if failed {
                    live.restore_origin(origin);
                    live.show_trash_action_error_notice(auth);
                }
            });
        });
    }

    pub(crate) fn open_single_trash_delete(
        &self,
        id: String,
        title: SharedString,
        auth: AuthorizationSnapshot,
        origin: Origin,
        target: ElementRef,
    ) {
        if !self.visible.get()
            || self.panel.host.covers_content()
            || !untracked(|| self.panel.host.active())
            || self.modal_active()
            || self.composing()
            || self.pending.get_untracked()
            || !self.published_in_trash()
        {
            return;
        }
        if self.page_authorization.get() != Some(auth)
            || self.panel.state.authorization_snapshot().ok() != Some(auth)
        {
            self.revoke_page();
            return;
        }
        let confirm = self.panel.owner.run(|| {
            Rc::new(ConfirmSession {
                kind: ConfirmKind::Single { id, title, origin },
                auth,
                target,
                busy: signal(false),
                error: signal(None),
            })
        });
        self.trash.confirm.set(Some(confirm));
    }

    fn cancel_trash_confirm(&self) {
        if self.panel.host.covers_content() {
            return;
        }
        let Some(req) = self.trash.confirm.get_untracked() else {
            return;
        };
        if req.busy.get_untracked() {
            return;
        }
        self.trash.confirm.set(None);
        match &req.kind {
            ConfirmKind::Single { origin, .. }
                if self.trash.detail.with_untracked(Option::is_none) =>
            {
                self.restore_origin(Origin {
                    target: origin.target,
                    row: origin.row.clone(),
                    viewport: origin.viewport,
                });
            }
            _ => self.restore_target(req.target),
        }
    }

    fn submit_trash_confirm(self: &Rc<Self>, req: Rc<ConfirmSession>) {
        if self.panel.host.covers_content()
            || req.busy.get_untracked()
            || !self.trash.is_confirm(&req)
        {
            return;
        }
        if self.panel.state.authorization_snapshot().ok() != Some(req.auth) {
            self.revoke_page();
            return;
        }
        req.busy.set(true);
        req.error.set(None);
        let live = self.clone();
        let state = self.panel.state.clone();
        let auth = req.auth;
        let single_id = match &req.kind {
            ConfirmKind::Single { id, .. } => Some(id.clone()),
            ConfirmKind::EmptyTrash { .. } => None,
        };
        self.panel.submit(async move {
            let result = blocking(move || match single_id {
                Some(id) => prompt_delete_permanent_at(id, auth, &state).map(|()| 1),
                None => prompt_empty_trash_at(auth, &state),
            })
            .await
            .unwrap_or_else(|_| Err(AppError::internal("Trash delete worker stopped")));
            batch(|| {
                if !live.trash.is_confirm(&req) {
                    return;
                }
                req.busy.set(false);
                let mut completed = false;
                let mut origin = None;
                let admitted = live.panel.state.publish_if_current(auth, || match result {
                    Ok(_) => {
                        completed = true;
                        origin = match &req.kind {
                            ConfirmKind::Single { origin: prev, .. } => Some(Origin {
                                target: prev.target,
                                row: prev.row.clone(),
                                viewport: prev.viewport,
                            }),
                            ConfirmKind::EmptyTrash { .. } => None,
                        };
                        live.trash.confirm.set(None);
                        if matches!(req.kind, ConfirmKind::Single { .. }) {
                            live.trash.detail.set(None);
                        }
                    }
                    Err(error) => req.error.set(Some(error.code)),
                });
                if !matches!(admitted, Ok(true)) && live.page_authorization.get() == Some(auth) {
                    live.revoke_page();
                } else if completed {
                    let focus_search = origin.is_none();
                    if focus_search {
                        live.change(super::Change::Reset);
                    } else {
                        live.reload(false, origin);
                    }
                    live.context.counts.refresh(&live.panel);
                    if focus_search {
                        let search = live.search_field;
                        after_render(move || search.focus());
                    }
                }
            });
        });
    }

    pub(crate) fn trash_detail_dialog(self: &Rc<Self>) -> Option<Dialog> {
        let req = self.trash.detail.get()?;
        let words = self.trash_words();
        let language = self.panel.language.get();
        let list_words = prompt_list::detail_labels(language);
        let badge_words = crate::classification_badges::BadgeWords::for_tag(language);
        let design = self.panel.design;
        let host = self.panel.host;
        let trash = self.trash.detail;
        let confirm = self.trash.confirm;
        let top = computed(move || {
            host.active() && trash.with(Option::is_some) && confirm.with(Option::is_none)
        });
        let body_scroll = element_ref();
        let dismiss = focus_ref();
        let delete_btn = focus_ref();
        after_render(move || dismiss.focus());

        let close_live = self.clone();
        let cancel_live = self.clone();
        let escape_live = self.clone();
        let restore_live = self.clone();
        let delete_live = self.clone();
        let restore_req = req.clone();
        let delete_req = req.clone();
        let title_req = req.clone();
        let body_req = req.clone();
        let state_req = req.clone();
        let status_req = req.clone();
        let type_live = self.clone();

        effect(move || {
            if top.get() {
                let escape_live = escape_live.clone();
                on_key_with("escape", modal_keys(), move |_| {
                    escape_live.close_trash_detail()
                });
            }
        });

        let header_title = computed(move || {
            title_req.body.with(|load| match load {
                DetailLoad::Ready(detail) => SharedString::from(detail.prompt.title.clone()),
                _ => title_req.initial_title.clone(),
            })
        });

        let actions_disabled = computed(move || {
            state_req.busy.get().is_some()
                || state_req.body.with(|load| match load {
                    DetailLoad::Ready(detail) => detail.prompt.is_locked,
                    DetailLoad::Loading | DetailLoad::Failed(_) => true,
                })
        });

        let busy = req.busy;
        let error = req.error;
        let content_view = dynamic(move || {
            let colors = design.get().colors;
            body_req.body.with(|load| match load {
                DetailLoad::Loading => text(words.loading_detail)
                    .test_id("trash-detail-loading")
                    .text_color(rgb(colors.muted))
                    .into_element(),
                DetailLoad::Failed(code) => text(detail_error_text(words, *code))
                    .test_id("trash-detail-error")
                    .into_element(),
                DetailLoad::Ready(detail) => {
                    let prompt = &detail.prompt;
                    let folder_value = detail.folder_name.as_deref().unwrap_or(words.no_folder);
                    let custom_type = prompt
                        .type_definition_id
                        .as_deref()
                        .and_then(|id| type_live.type_name(id));
                    let kind_label = custom_type
                        .as_deref()
                        .unwrap_or_else(|| prompt_list::kind_label(prompt.prompt_type, language));
                    let mut statuses = Vec::new();
                    if prompt.is_locked {
                        statuses.push(list_words.locked);
                    } else if prompt.is_private {
                        statuses.push(list_words.private);
                    }
                    if prompt.is_pinned {
                        statuses.push(list_words.pinned);
                    }
                    if prompt.is_favorite {
                        statuses.push(list_words.favorite);
                    }
                    let mut metadata = view()
                        .test_id("trash-detail-metadata")
                        .flex_col()
                        .gap_1()
                        .rounded(px(6.))
                        .bg(rgb(colors.well()))
                        .p_3()
                        .child(
                            text(format!("{}: {}", words.deleted_at, detail.deleted_at))
                                .test_id("trash-detail-deleted")
                                .tabular_nums(),
                        )
                        .child(
                            text(format!("{}: {folder_value}", words.folder))
                                .test_id("trash-detail-folder"),
                        )
                        .child(text(format!("{}: {kind_label}", list_words.kind)))
                        .child(
                            text(format!(
                                "{}: {}",
                                list_words.revision, prompt.current_version
                            ))
                            .tabular_nums(),
                        )
                        .child(
                            text(format!("{}: {}", list_words.uses, prompt.usage_count))
                                .tabular_nums(),
                        );
                    if !prompt.tags.is_empty() {
                        metadata = metadata.child(text(format!(
                            "{}: {}",
                            list_words.tags,
                            prompt.tags.join(", ")
                        )));
                    }
                    if let Some(badges) = crate::classification_badges::full_group(
                        "trash-detail-badges",
                        &prompt.agents,
                        &prompt.models,
                        design,
                        badge_words,
                    ) {
                        metadata = metadata.child(
                            view()
                                .flex_col()
                                .gap_1()
                                .pt_1()
                                .child(
                                    text(badge_words.classification_label)
                                        .text_xs()
                                        .text_color(move || rgb(design.get().colors.muted)),
                                )
                                .child(badges),
                        );
                    }
                    if !statuses.is_empty() {
                        metadata = metadata.child(text(statuses.join(" · ")));
                    }
                    let mut body = view().flex_col().gap_3().child(metadata);
                    if prompt.is_locked {
                        body = body.child(
                            text(words.unlock_detail)
                                .test_id("trash-detail-locked")
                                .text_base(),
                        );
                    } else {
                        let mut sections = Vec::new();
                        if let Some(desc) = prompt
                            .description
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            sections.push(read_only_section(words.description, desc, colors));
                        }
                        if let Some(sys) = prompt
                            .system_prompt
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            sections.push(read_only_section(words.system_prompt, sys, colors));
                        }
                        if !prompt.user_prompt.trim().is_empty() {
                            sections.push(read_only_section(
                                words.user_prompt,
                                &prompt.user_prompt,
                                colors,
                            ));
                        }
                        if !prompt.messages.is_empty() {
                            let formatted = prompt
                                .messages
                                .iter()
                                .map(|msg| format!("{}: {}", msg.role, msg.content))
                                .collect::<Vec<_>>()
                                .join("\n\n");
                            sections.push(read_only_section(words.messages, &formatted, colors));
                        }
                        let mut content = view().flex_col().gap_2().child(
                            text(words.content)
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD),
                        );
                        if sections.is_empty() {
                            content =
                                content.child(text(words.no_content).text_color(rgb(colors.muted)));
                        } else {
                            content = content.children(sections);
                        }
                        body = body.child(content);
                    }
                    body.into_element()
                }
            })
        });

        let panel = overlay(design)
            .test_id("trash-detail-dialog")
            .role(AccessibilityRole::Dialog)
            .label(move || format!("{}: {}", words.detail_title, header_title.get()))
            .capture_keys(scroll_keys())
            .on_key_down(move |event: &KeyEvent| {
                if !event.default_prevented || event.is_composing {
                    return;
                }
                let delta = match event.key.as_str() {
                    "ArrowUp" => -40.,
                    "ArrowDown" => 40.,
                    "PageUp" => -200.,
                    "PageDown" => 200.,
                    "Home" => return body_scroll.scroll_to(point(px(0.), px(0.)), false),
                    "End" => return body_scroll.scroll_to_end(false),
                    _ => return,
                };
                body_scroll.scroll_by(point(px(0.), px(delta)));
            })
            .text_color(move || rgb(design.get().colors.ink))
            .text_sm()
            .flex_col()
            .w_full()
            .max_w(px(640.))
            .h_full()
            .max_h(px(560.))
            .p_6()
            .gap_4()
            .child(
                text(move || header_title.get())
                    .test_id("trash-detail-title")
                    .role(AccessibilityRole::Header)
                    .flex_none()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                scroll()
                    .test_id("trash-detail-body")
                    .element_ref(&body_scroll)
                    .flex_1()
                    .min_h(px(0.))
                    .child(content_view),
            )
            .child(dynamic(move || {
                let message = match busy.get() {
                    Some(DetailAction::Restore) => words.restoring,
                    None => detail_error_text(words, error.get()?),
                };
                Some(
                    text(message)
                        .test_id("trash-detail-status")
                        .accessibility_live_region(|| LiveRegion::Polite),
                )
            }))
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .flex_none()
                    .justify_end()
                    .gap_2()
                    .child(
                        dialog_button(words.close, design, false, move || {
                            close_live.close_trash_detail()
                        })
                        .test_id("trash-detail-close")
                        .element_ref(&dismiss)
                        .disabled(move || status_req.busy.get().is_some()),
                    )
                    .child(
                        dialog_button(words.restore, design, false, move || {
                            restore_live.restore_trash_item(restore_req.clone())
                        })
                        .test_id("trash-detail-restore")
                        .disabled(actions_disabled)
                        .disabled_style(move |s| s.bg(rgb(design.get().colors.well()))),
                    )
                    .child(
                        dialog_button(words.permanent_delete, design, false, move || {
                            delete_live.request_single_delete(&delete_req, delete_btn)
                        })
                        .test_id("trash-detail-delete")
                        .element_ref(&delete_btn)
                        .disabled(actions_disabled)
                        .disabled_style(move |s| s.bg(rgb(design.get().colors.well()))),
                    ),
            );
        Some(
            modal()
                .animation(ModalAnimation::None)
                .close_on_escape(false)
                .close_on_backdrop_press(false)
                .on_cancel(move || cancel_live.close_trash_detail())
                .child(self.panel.blocking(panel, move || top.get()).p_6()),
        )
    }

    pub(crate) fn trash_confirm_dialog(self: &Rc<Self>) -> Option<Dialog> {
        let req = self.trash.confirm.get()?;
        let words = self.trash_words();
        let design = self.panel.design;
        let host = self.panel.host;
        let is_empty = matches!(req.kind, ConfirmKind::EmptyTrash { .. });
        let (title, body_text, confirm_label) = match &req.kind {
            ConfirmKind::Single { title, .. } => (
                words.confirm_delete_one_title,
                format!("{title}\n\n{}", words.confirm_delete_one_body),
                words.permanent_delete,
            ),
            ConfirmKind::EmptyTrash { count } => (
                words.confirm_empty_title,
                words.empty_warning(*count),
                words.empty_trash,
            ),
        };
        let cancel_btn = focus_ref();
        // High-friction confirmation: default focus lands on Cancel.
        after_render(move || cancel_btn.focus());
        let escape_live = self.clone();
        let cancel_live = self.clone();
        let dismiss_live = self.clone();
        let submit_live = self.clone();
        let submit_req = req.clone();
        let busy = req.busy;
        let error = req.error;
        effect(move || {
            if host.active() {
                let escape_live = escape_live.clone();
                on_key_with("escape", modal_keys(), move |_| {
                    escape_live.cancel_trash_confirm()
                });
            }
        });
        let panel = overlay(design)
            .test_id("trash-confirm-dialog")
            .role(AccessibilityRole::AlertDialog)
            .label(title)
            .text_color(move || rgb(design.get().colors.ink))
            .text_sm()
            .flex_col()
            .w_full()
            .max_w(px(520.))
            .p_5()
            .gap_3()
            .child(
                text(title)
                    .role(AccessibilityRole::Header)
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(text(body_text).test_id("trash-confirm-body").tabular_nums())
            .child(dynamic(move || {
                let message = if busy.get() {
                    words.deleting
                } else {
                    confirm_error_text(words, is_empty, error.get()?)
                };
                Some(
                    text(message)
                        .test_id("trash-confirm-status")
                        .accessibility_live_region(|| LiveRegion::Polite),
                )
            }))
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .child(
                        dialog_button(words.cancel, design, false, move || {
                            cancel_live.cancel_trash_confirm()
                        })
                        .test_id("trash-confirm-cancel")
                        .element_ref(&cancel_btn)
                        .disabled(busy),
                    )
                    .child(
                        dialog_button(confirm_label, design, true, move || {
                            submit_live.submit_trash_confirm(submit_req.clone())
                        })
                        .test_id("trash-confirm-submit")
                        .disabled(busy),
                    ),
            );
        Some(
            modal()
                .animation(ModalAnimation::None)
                .close_on_escape(false)
                .close_on_backdrop_press(false)
                .on_cancel(move || dismiss_live.cancel_trash_confirm())
                .child(self.panel.blocking(panel, move || host.active()).p_5()),
        )
    }
}
