mod history;
mod labels;
mod matrix;
mod profiles;
mod sets;
mod stream;

use super::{CODE_FONT, Editor, Form, column, label, row};
use nsh_core::{LiveRegion, prelude::*};
use prompthub_core::{
    commands::{evaluation as api, version::prompt_version_list},
    error::{AppError, ErrorCode},
    models::{
        ExecutionProfileRevision as Profile, PromptMessage, PromptRun, PromptRunInput, Variable,
    },
    state::{AppState, AuthorizationSnapshot},
};
use std::{collections::BTreeMap, rc::Rc};

crate::catalog!(
    Words,
    "playground",
    title,
    setup,
    profiles,
    history,
    sets,
    matrix,
    labels,
    save_first,
    saved_only,
    revision,
    profile,
    profile_name,
    refresh,
    new_profile,
    save_profile,
    no_profile,
    offline,
    remote,
    endpoint,
    model,
    parameters,
    key,
    present,
    absent,
    clear_key,
    invalid,
    in_use,
    required,
    render,
    run,
    running,
    stopping,
    output,
    inputs,
    success,
    cancelled,
    error,
    unlock,
    blocked,
    failed,
    usage,
    again,
    missing_variable,
    timeout,
    unreachable,
    bad_response,
    redirect,
    interrupted,
    run_failure,
);

// v8 stores historical provider messages as text. Only render known safe
// fields, never nested transport diagnostics, URLs or request parameters.
impl Words {
    fn failure(&self, message: &str) -> String {
        if let Some(name) = message
            .strip_prefix("[VALIDATION] required variable ")
            .and_then(|s| s.strip_suffix(" is missing"))
            .filter(|s| s.starts_with('`') && s.ends_with('`'))
        {
            return format!("{} {name}", self.missing_variable);
        }
        if let Some(status) = message
            .strip_prefix("provider returned HTTP ")
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|s| (100..=599).contains(s))
        {
            return format!("HTTP {status}");
        }
        match message {
            "provider request timed out" => self.timeout,
            "interrupted by application restart" => self.interrupted,
            "only HTTP and HTTPS outbound URLs are allowed" => self.blocked,
            "provider redirect omitted Location" | "too many provider redirects" => self.redirect,
            "provider response omitted message content" | "provider returned invalid UTF-8" => {
                self.bad_response
            }
            _ if message.starts_with("invalid provider redirect:") => self.redirect,
            _ if message.starts_with("invalid provider response:")
                || message.starts_with("invalid provider stream event:") =>
            {
                self.bad_response
            }
            _ if message.starts_with("[SSRF_BLOCKED]")
                || message.ends_with(" resolves to a non-public address")
                || message.ends_with(" names the local machine") =>
            {
                self.blocked
            }
            _ if message.starts_with("[UNAUTHORIZED]") || message.starts_with("[LOCKED]") => {
                self.unlock
            }
            _ if message.starts_with("provider request failed:")
                || message.starts_with("failed to resolve host ")
                || message.starts_with("failed to read provider stream:")
                || message.ends_with(" did not resolve to an address") =>
            {
                self.unreachable
            }
            _ => self.run_failure,
        }
        .to_owned()
    }
}

#[test]
fn recorded_failures_are_localized_without_transport_details() {
    let zh = Words::for_tag("zh");
    assert_eq!(
        zh.failure("[VALIDATION] required variable `城市` is missing"),
        "缺少必填变量 `城市`"
    );
    assert_eq!(zh.failure("provider request timed out"), "请求服务超时。");
    assert_eq!(
        zh.failure("provider returned HTTP 429?token=value"),
        zh.run_failure
    );
    assert_eq!(
        zh.failure("host `example.invalid` resolves to a non-public address"),
        zh.blocked
    );
    assert_eq!(
        zh.failure("invalid provider stream event: sensitive"),
        zh.bad_response
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Setup,
    Profiles,
    History,
    Sets,
    Matrix,
    Labels,
}

struct Revision {
    id: String,
    version: i64,
    variables: Vec<Variable>,
    private: bool,
}

#[derive(Clone, Copy)]
struct Play {
    form: Form,
    editor: Stored<Rc<Editor>>,
    owner: Owner,
    access: AuthorizationSnapshot,
    w: &'static Words,
    prompt: Stored<String>,
    revisions: Signal<Vec<Revision>>,
    selected: Signal<usize>,
    profiles: Signal<Vec<Profile>>,
    profile: Signal<Option<usize>>,
    profile_draft: profiles::Draft,
    inputs: Signal<BTreeMap<String, String>>,
    section: Signal<Section>,
    busy: Signal<bool>,
    notice: Signal<String>,
    preview: Signal<Option<Vec<PromptMessage>>>,
    result: Signal<Option<Rc<PromptRun>>>,
    stream: stream::Stream,
}

fn saved_versions(id: String, state: &AppState) -> Result<Vec<Revision>, AppError> {
    let revisions = prompt_version_list(id, state)?
        .into_iter()
        .rev()
        .map(|v| Revision {
            id: v.id,
            version: v.version,
            variables: v.variables,
            private: v.is_private,
        })
        .collect::<Vec<_>>();
    if revisions.is_empty() {
        return Err(AppError::not_found("missing saved revision"));
    }
    Ok(revisions)
}

// This owner survives navigation between editor pages, but not closing the
// editor, replacing the prompt or changing the authorization generation.
#[derive(Clone, Copy)]
pub(super) struct Drafts {
    owner: Owner,
    sets: Signal<Option<sets::Draft>>,
    profile: profiles::Draft,
    busy: Signal<bool>,
    notice: Signal<String>,
}

impl Drafts {
    pub(super) fn new() -> Self {
        Self {
            owner: Owner::current(),
            sets: signal_with(None, SignalEquals::Never),
            profile: profiles::Draft::new(),
            busy: signal(false),
            notice: signal(String::new()),
        }
    }
}

impl Form {
    pub(super) fn playground(self, editor: Rc<Editor>, drafts: Drafts) -> View {
        let w = Words::for_tag(editor.panel.language.get());
        let Some(access) = editor.authorization.get_untracked() else {
            return column().child(text(w.unlock));
        };
        let session = editor.session.borrow();
        session.existing.get();
        let Some(id) = session.id().map(str::to_owned) else {
            return column().child(text(w.save_first));
        };
        drop(session);
        let play = Play {
            form: self,
            editor: stored(editor.clone()),
            owner: Owner::current(),
            access,
            w,
            prompt: stored(id.clone()),
            revisions: signal_with(Vec::new(), SignalEquals::Never),
            selected: signal(0),
            profiles: signal(Vec::new()),
            profile: signal(None),
            profile_draft: drafts.profile,
            inputs: signal(BTreeMap::new()),
            section: signal(Section::Setup),
            busy: signal(false),
            notice: signal(String::new()),
            preview: signal(None),
            result: signal(None),
            stream: stream::Stream::new(),
        };
        let ready = signal(None);
        self.run(
            &editor,
            move |state| Ok((saved_versions(id, state)?, api::profile_list(state)?)),
            move |result| match result {
                Ok((revisions, profiles)) => {
                    play.revisions.set(revisions);
                    // Never silently choose a remote destination for a new run.
                    play.profile
                        .set(profiles.iter().position(|p| p.provider == "mock"));
                    play.profiles.set(profiles);
                    ready.set(Some(true));
                }
                Err(_) => ready.set(Some(false)),
            },
        );
        column().child(dynamic(move || match ready.get() {
            None => column().child(text(self.w.loading)),
            Some(false) => column().child(text(w.failed)),
            Some(true) => play.view(drafts),
        }))
    }
}

impl Play {
    fn view(self, drafts: Drafts) -> View {
        let set_page = Self {
            owner: drafts.owner,
            busy: drafts.busy,
            notice: drafts.notice,
            ..self
        };
        let current = move |section| {
            if section == Section::Sets {
                set_page
            } else {
                self
            }
        };
        let panel = element_ref();
        let sections = self.form.tabs(
            row()
                .test_id("play-tabs")
                .gap_1()
                .pb_2()
                .border_b_1()
                .border_color(move || rgb(self.form.design.get().colors.line)),
            [
                ("play-setup", self.w.setup, Section::Setup),
                ("play-profiles", self.w.profiles, Section::Profiles),
                ("play-history", self.w.history, Section::History),
                ("play-sets", self.w.sets, Section::Sets),
                ("play-matrix", self.w.matrix, Section::Matrix),
                ("play-labels", self.w.labels, Section::Labels),
            ],
            self.section,
            panel,
            move || current(self.section.get()).busy.get(),
            move |section| {
                self.clear();
                self.section.set(section);
            },
        );
        view()
            .test_id("editor-playground-pane")
            .min_w(px(0.))
            .flex_col()
            .gap_3()
            .child(sections)
            .child(dynamic(move || {
                self.stream.active.get().then(|| self.running())
            }))
            .child(dynamic(move || {
                let message = current(self.section.get()).notice.get();
                (!message.is_empty()).then(|| {
                    text(message)
                        .test_id("play-notice")
                        .role(AccessibilityRole::Status)
                        .font_weight(FontWeight::SEMIBOLD)
                        .accessibility_live_region(|| LiveRegion::Polite)
                })
            }))
            .child(
                view()
                    .role(AccessibilityRole::TabPanel)
                    .element_ref(&panel)
                    .flex_col()
                    .min_w(px(0.))
                    .child(dynamic(move || {
                        if self.stream.active.get() {
                            return column();
                        }
                        match self.section.get() {
                            Section::Setup => self.setup(),
                            Section::Profiles => self.profile_view(),
                            Section::History => self.history(),
                            Section::Sets => set_page.sets(drafts.sets),
                            Section::Matrix => self.matrix(),
                            Section::Labels => self.labels(),
                        }
                    })),
            )
    }

    fn clear(self) {
        self.preview.set(None);
        self.result.set(None);
        self.notice.set(String::new());
    }

    fn error(self, error: AppError) {
        self.notice.set(
            match error.code {
                ErrorCode::Unauthorized | ErrorCode::Locked => self.w.unlock,
                ErrorCode::SsrfBlocked => self.w.blocked,
                ErrorCode::Validation => self.w.invalid,
                ErrorCode::Conflict => self.w.in_use,
                _ => self.w.failed,
            }
            .into(),
        );
    }

    fn task<T: Send + 'static>(
        self,
        work: impl FnOnce(&AppState) -> Result<T, AppError> + Send + 'static,
        finish: impl FnOnce(T) + 'static,
    ) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        self.notice.set(self.form.w.loading.into());
        self.owner.run(|| {
            self.editor.with(|editor| {
                self.form.run(editor, work, move |result| {
                    self.busy.set(false);
                    self.notice.set(String::new());
                    match result {
                        Ok(value) => finish(value),
                        Err(error) => self.error(error),
                    }
                })
            })
        });
    }

    fn setup(self) -> View {
        let versions = self.revisions.with(|items| {
            let mut track = self.form.segmented_track();
            for (i, revision) in items.iter().enumerate() {
                track = track.child(
                    self.form
                        .segment(
                            &format!("play-revision-{i}"),
                            format!("v{}", revision.version),
                            move || self.selected.get() == i,
                            move || {
                                if !self.busy.get_untracked() && self.selected.get_untracked() != i
                                {
                                    self.clear();
                                    self.inputs.set(BTreeMap::new());
                                    self.selected.set(i);
                                }
                            },
                        )
                        .disabled(self.busy),
                );
            }
            view()
                .min_w(px(0.))
                .flex_col()
                .gap_2()
                .child(self.form.section_heading(self.w.revision))
                .child(
                    row().child(track).child(
                        self.form
                            .button("play-reload", self.w.refresh, move || {
                                let id = self.prompt.with(|id| id.clone());
                                self.task(
                                    move |state| saved_versions(id, state),
                                    move |revisions| {
                                        // Refresh the choices, not the user's pinned revision or inputs.
                                        let id = self.revisions.with_untracked(|old| {
                                            old[self.selected.get_untracked()].id.clone()
                                        });
                                        if let Some(index) =
                                            revisions.iter().position(|revision| revision.id == id)
                                        {
                                            self.selected.set(index);
                                        } else {
                                            self.clear();
                                            self.inputs.set(BTreeMap::new());
                                            self.selected.set(0);
                                        }
                                        self.revisions.set(revisions);
                                    },
                                );
                            })
                            .disabled(self.busy),
                    ),
                )
        });
        let mut controls = row().child(
            self.form
                .button("play-render", self.w.render, move || self.submit(false))
                .disabled(self.busy),
        );
        if self.profile.get_untracked().is_some() {
            controls = controls.child(
                self.form
                    .primary_button("play-run", self.w.run, move || self.submit(true))
                    .disabled(self.busy),
            );
        } else {
            controls = controls.child(
                self.form
                    .button("play-choose", self.w.no_profile, move || {
                        self.section.set(Section::Profiles)
                    })
                    .disabled(self.busy),
            );
        }
        // Wrap the result below setup when the two reading columns no longer
        // fit. A result must not remount the controls holding the current inputs.
        let setup = self
            .form
            .lane()
            .child(self.form.muted_note(self.w.saved_only))
            .child(versions)
            .child(self.profile_summary())
            .child(dynamic(move || {
                self.revisions
                    .with(|list| self.fields(&list[self.selected.get()]))
            }))
            .child(controls);
        view()
            .flex_row()
            .flex_wrap()
            .items_start()
            .gap_4()
            .child(setup)
            .child(dynamic(move || {
                if self.result.with(Option::is_some) {
                    Some(self.form.lane().child(self.detail()))
                } else {
                    self.preview.with(|messages| {
                        messages
                            .as_ref()
                            .map(|m| self.form.lane().child(self.messages(m)))
                    })
                }
            }))
    }

    fn fields(self, revision: &Revision) -> View {
        if revision.private && !self.access.is_unlocked() {
            return column().child(text(self.w.unlock));
        }
        let mut fields = column();
        for (i, variable) in revision.variables.iter().enumerate() {
            let name = variable.name.clone();
            let key = name.clone();
            let default = variable.default_value.clone().unwrap_or_default();
            let mut caption = variable.label.clone().unwrap_or_else(|| name.clone());
            if variable.required {
                caption.push_str(" *");
            }
            if !default.is_empty() {
                caption.push_str(&format!(" · {}: {default}", self.form.l.default_value));
            }
            fields = fields.child(self.form.input(
                &format!("play-input-{i}"),
                caption,
                move || {
                    self.inputs
                        .with(|values| values.get(&key).unwrap_or(&default).clone())
                },
                if variable.r#type == "textarea" {
                    84.
                } else {
                    0.
                },
                move |value| self.change_input(&name, value),
            ));
            if variable.r#type == "select"
                && let Some(options) = &variable.options
            {
                let mut choices = row();
                for (j, option) in options.iter().enumerate() {
                    let name = variable.name.clone();
                    let check_key = variable.name.clone();
                    let check_default = variable.default_value.clone().unwrap_or_default();
                    let check_option = option.clone();
                    let value = option.clone();
                    choices = choices.child(self.form.chip_toggle(
                        &format!("play-option-{i}-{j}"),
                        option.clone(),
                        move || {
                            self.inputs.with(|values| {
                                values
                                    .get(&check_key)
                                    .map(String::as_str)
                                    .unwrap_or(&check_default)
                                    == check_option
                            })
                        },
                        move || self.change_input(&name, &value),
                    ));
                }
                fields = fields.child(choices);
            }
        }
        fields
    }

    fn change_input(self, key: &str, value: &str) {
        self.inputs.update(|values| {
            values.insert(key.to_owned(), value.to_owned());
        });
        self.clear();
    }

    fn submit(self, run: bool) {
        if self.busy.get_untracked() {
            return;
        }
        self.clear();
        let inputs = self.inputs.get_untracked();
        let Some(id) = self.revisions.with(|items| {
            let revision = &items[self.selected.get_untracked()];
            if revision.private && !self.access.is_unlocked() {
                self.notice.set(self.w.unlock.into());
                return None;
            }
            if let Some(missing) = revision.variables.iter().find(|v| {
                v.required
                    && inputs
                        .get(&v.name)
                        .or(v.default_value.as_ref())
                        .is_none_or(|s| s.trim().is_empty())
            }) {
                self.notice
                    .set(format!("{}: {}", self.w.required, missing.name));
                return None;
            }
            Some(revision.id.clone())
        }) else {
            return;
        };
        if run {
            let Some(index) = self.profile.get_untracked() else {
                return;
            };
            self.start(PromptRunInput {
                prompt_revision_id: id,
                profile_revision_id: self
                    .profiles
                    .with_untracked(|profiles| profiles[index].id.clone()),
                inputs,
                test_case_id: None,
            });
        } else {
            let original = inputs.clone();
            self.task(
                move |state| api::render(id, inputs, state),
                move |rendered| {
                    if self.inputs.with_untracked(|values| *values == original) {
                        self.preview.set(Some(rendered.messages));
                    }
                },
            );
        }
    }

    fn messages(self, messages: &[PromptMessage]) -> View {
        let mut list = view().min_w(px(0.)).flex_col().gap_3();
        for (i, message) in messages.iter().enumerate() {
            let role = match message.role.as_str() {
                "system" => self.form.l.system_role,
                "assistant" => self.form.l.assistant,
                _ => self.form.l.user_role,
            };
            list = list.child(
                view()
                    .min_w(px(0.))
                    .flex_col()
                    .gap_1()
                    .child(self.form.section_heading(format!("{}. {role}", i + 1)))
                    .child(
                        self.form.reading_well().p_3().child(
                            text(message.content.clone())
                                .test_id(&format!("play-message-{i}"))
                                .max_w_full()
                                .text_color(move || rgb(self.form.design.get().colors.ink)),
                        ),
                    ),
            );
        }
        list
    }
}
