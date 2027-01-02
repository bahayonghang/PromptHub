use super::*;
use crate::controls::text_input;
use nsh_core::{AutoCapitalize, element::Composition};
use prompthub_core::models::ExecutionProfileInput;

// Keep unfinished settings for this immutable revision. Never move a typed
// credential or a pending key removal out of the mounted profile form.
#[derive(Clone, Copy)]
pub(super) struct Draft {
    revision: Stored<Option<String>>,
    name: Signal<String>,
    remote: Signal<bool>,
    endpoint: Signal<String>,
    model: Signal<String>,
    parameters: Signal<String>,
}

impl Draft {
    pub(super) fn new() -> Self {
        Self {
            revision: stored(None),
            name: signal(String::new()),
            remote: signal(false),
            endpoint: signal(String::new()),
            model: signal("deterministic".into()),
            parameters: signal("{}".into()),
        }
    }

    fn select(self, profile: Option<&Profile>) {
        if self
            .revision
            .with(|id| id.as_ref() == profile.map(|p| &p.id))
        {
            return;
        }
        self.revision.replace(profile.map(|p| p.id.clone()));
        self.name
            .set(profile.map(|p| p.name.clone()).unwrap_or_default());
        self.remote
            .set(profile.is_some_and(|p| p.provider == "openai-compatible"));
        self.endpoint
            .set(profile.and_then(|p| p.endpoint.clone()).unwrap_or_default());
        self.model
            .set(profile.map_or_else(|| "deterministic".into(), |p| p.model.clone()));
        self.parameters
            .set(profile.map_or_else(|| "{}".into(), |p| p.parameters.to_string()));
    }
}

impl Play {
    pub(super) fn profile_summary(self) -> View {
        let mut line = row().child(self.form.section_heading(self.w.profile));
        if let Some(i) = self.profile.get_untracked() {
            let description = self.profiles.with_untracked(|profiles| {
                let p = &profiles[i];
                let provider = p.endpoint.as_deref().unwrap_or(self.w.offline);
                let key = if p.has_credential {
                    self.w.present
                } else {
                    self.w.absent
                };
                format!(
                    "{} v{} · {} · {provider} · {key}",
                    p.name, p.revision, p.model
                )
            });
            line = line.child(text(description).text_sm().tabular_nums());
        }
        line
    }

    pub(super) fn profile_view(self) -> View {
        let list = dynamic(move || {
            self.profiles.with(|profiles| {
                let mut items = row().child(
                    self.form
                        .chip_toggle(
                            "play-new",
                            self.w.new_profile,
                            move || self.profile.get().is_none(),
                            move || self.select(None),
                        )
                        .disabled(self.busy),
                );
                for (i, profile) in profiles.iter().enumerate() {
                    items = items.child(
                        self.form
                            .chip_toggle(
                                &format!("play-profile-{i}"),
                                format!("{} v{}", profile.name, profile.revision),
                                move || self.profile.get() == Some(i),
                                move || self.select(Some(i)),
                            )
                            .disabled(self.busy),
                    );
                }
                view()
                    .min_w(px(0.))
                    .flex_col()
                    .gap_2()
                    .child(self.form.section_heading(self.w.profiles))
                    .child(items)
            })
        });
        view()
            .min_w(px(0.))
            .flex_col()
            .gap_4()
            .child(list)
            .child(self.form.divider())
            .child(dynamic(move || {
                // Remount on selection only, never on keystrokes or validation.
                let selected = self.profile.get();
                self.profiles
                    .with(|profiles| self.edit_profile(selected.map(|i| &profiles[i])))
            }))
    }

    fn select(self, index: Option<usize>) {
        if !self.busy.get_untracked() {
            self.clear();
            self.profile.set(index);
        }
    }

    fn edit_profile(self, profile: Option<&Profile>) -> View {
        let f = self.form;
        let w = self.w;
        self.profile_draft.select(profile);
        let Draft {
            name,
            remote,
            endpoint,
            model,
            parameters,
            ..
        } = self.profile_draft;
        let secret = signal(String::new());
        let clear = signal(false);
        let has_key = profile.is_some_and(|p| p.has_credential);
        let provider_track = f
            .segmented_track()
            .test_id("play-provider-segmented")
            .child(f.segment(
                "play-offline",
                w.offline,
                move || !remote.get(),
                move || {
                    remote.set(false);
                    secret.set(String::new());
                },
            ))
            .child(f.segment(
                "play-remote",
                w.remote,
                move || remote.get(),
                move || remote.set(true),
            ));
        let body = column()
            .child(f.field("play-name", w.profile_name, name, 0.))
            .child(row().child(provider_track))
            .child(dynamic(move || {
                remote.get().then(|| {
                    let target = element_ref();
                    let mut group = column()
                        .child(f.field("play-endpoint", w.endpoint, endpoint, 0.))
                        .child(f.muted_note(if has_key { w.present } else { w.absent }));
                    if self.access.is_unlocked() {
                        group = group.child(
                            view().flex_col().gap_1().child(label(w.key)).child(
                                text_input(w.key, f.design)
                                    .test_id("play-key")
                                    .masked(true)
                                    .auto_correct(false)
                                    .auto_capitalize(AutoCapitalize::None)
                                    .element_ref(&target)
                                    .value(secret)
                                    .readonly(clear)
                                    .on_composition_change(move |e: &Composition| {
                                        f.composing.set(e.composing)
                                    })
                                    .on_blur(move || f.composing.set(false))
                                    .on_change(move |s: &str| {
                                        if f.live()
                                            && target.node().is_some()
                                            && !clear.get_untracked()
                                        {
                                            secret.set(s.to_owned());
                                        }
                                    }),
                            ),
                        );
                        if has_key {
                            group = group.child(row().child(f.chip_toggle(
                                "play-clear-key",
                                w.clear_key,
                                move || clear.get(),
                                move || {
                                    secret.set(String::new());
                                    clear.update(|v| *v = !*v);
                                },
                            )));
                        }
                    } else {
                        group = group.child(f.muted_note(w.unlock));
                    }
                    group
                })
            }))
            .child(f.field("play-model", w.model, model, 0.))
            .child(f.field("play-parameters", w.parameters, parameters, 80.));
        let source = profile.map(|p| (p.profile_id.clone(), p.id.clone()));
        let save = f
            .primary_button("play-save", w.save_profile, move || {
                if self.busy.get_untracked() {
                    return;
                }
                let remote = remote.get_untracked();
                let address = remote.then(|| endpoint.get_untracked().trim().to_owned());
                let Ok(parameters) =
                    parameters.with_untracked(|s| serde_json::from_str::<serde_json::Value>(s))
                else {
                    return self.notice.set(w.invalid.into());
                };
                if address.as_ref().is_some_and(|s| !valid_endpoint(s)) || !parameters.is_object() {
                    return self.notice.set(w.invalid.into());
                }
                let credential = if !remote || clear.get_untracked() {
                    Some(String::new())
                } else if secret.with_untracked(String::is_empty) {
                    None
                } else {
                    Some(secret.get_untracked())
                };
                secret.set(String::new());
                let input = ExecutionProfileInput {
                    name: name.get_untracked(),
                    model: model.get_untracked(),
                    parameters,
                    provider: if remote { "openai-compatible" } else { "mock" }.into(),
                    endpoint: address,
                    credential,
                    profile_id: source.as_ref().map(|s| s.0.clone()),
                };
                let base = source.as_ref().map(|s| s.1.clone());
                let access = self.access;
                self.task(
                    move |state| {
                        let saved = api::profile_save_at(input, base.as_deref(), access, state)?;
                        Ok((api::profile_list(state)?, saved.id))
                    },
                    move |(profiles, id)| {
                        self.profile.set(profiles.iter().position(|p| p.id == id));
                        self.profiles.set(profiles);
                        self.notice.set(f.w.saved.into());
                    },
                );
            })
            .disabled(self.busy);
        body.child(row().child(save))
    }
}

// A credential belongs only in the masked field. The shared provider checks
// DNS and every redirect when it sends the request, not during form editing.
fn valid_endpoint(raw: &str) -> bool {
    reqwest::Url::parse(raw).is_ok_and(|url| {
        matches!(url.scheme(), "https" | "http")
            && url.username().is_empty()
            && url.password().is_none()
            && !url.query_pairs().any(|(k, _)| {
                matches!(
                    k.to_ascii_lowercase().as_str(),
                    "api_key" | "api-key" | "key" | "token" | "access_token"
                )
            })
    })
}
