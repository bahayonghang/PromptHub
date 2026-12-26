use super::*;
use crate::controls::text_input;
use nsh_core::{AutoCapitalize, element::Composition};
use prompthub_core::models::ExecutionProfileInput;

impl Play {
    pub(super) fn profile_summary(self) -> View {
        let mut line = row().child(label(self.w.profile));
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
            line = line.child(text(description));
        }
        line
    }

    pub(super) fn profile_view(self) -> View {
        let list = dynamic(move || {
            self.profiles.with(|profiles| {
                let mut items = row().child(
                    self.form
                        .choice(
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
                            .choice(
                                &format!("play-profile-{i}"),
                                format!("{} v{}", profile.name, profile.revision),
                                move || self.profile.get() == Some(i),
                                move || self.select(Some(i)),
                            )
                            .disabled(self.busy),
                    );
                }
                items
            })
        });
        column().child(list).child(dynamic(move || {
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
        let name = signal(profile.map(|p| p.name.clone()).unwrap_or_default());
        let remote = signal(profile.is_some_and(|p| p.provider == "openai-compatible"));
        let endpoint = signal(profile.and_then(|p| p.endpoint.clone()).unwrap_or_default());
        let model = signal(profile.map_or_else(|| "deterministic".into(), |p| p.model.clone()));
        let parameters = signal(profile.map_or_else(|| "{}".into(), |p| p.parameters.to_string()));
        let secret = signal(String::new());
        let clear = signal(false);
        let has_key = profile.is_some_and(|p| p.has_credential);
        let mut body = column()
            .child(f.field("play-name", w.profile_name, name, 0.))
            .child(
                row()
                    .child(f.choice(
                        "play-offline",
                        w.offline,
                        move || !remote.get(),
                        move || {
                            remote.set(false);
                            secret.set(String::new());
                        },
                    ))
                    .child(f.choice(
                        "play-remote",
                        w.remote,
                        move || remote.get(),
                        move || remote.set(true),
                    )),
            )
            .child(dynamic(move || {
                remote.get().then(|| {
                    let target = element_ref();
                    let mut group = column()
                        .child(f.field("play-endpoint", w.endpoint, endpoint, 0.))
                        .child(text(if has_key { w.present } else { w.absent }));
                    if self.access.is_unlocked() {
                        group = group.child(
                            view().flex_col().gap_1().child(label(w.key)).child(
                                text_input(w.key, f.design.colors)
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
                            group = group.child(row().child(f.choice(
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
                        group = group.child(text(w.unlock));
                    }
                    group
                })
            }))
            .child(f.field("play-model", w.model, model, 0.))
            .child(f.field("play-parameters", w.parameters, parameters, 80.));
        let source = profile.map(|p| (p.profile_id.clone(), p.id.clone()));
        let save = f
            .button("play-save", w.save_profile, move || {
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
        body = body.child(row().child(save));
        if let Some(p) = profile {
            let confirm = signal(false);
            let latest = self.profiles.with_untracked(|profiles| {
                profiles
                    .iter()
                    .filter(|item| item.profile_id == p.profile_id)
                    .max_by_key(|item| item.revision)
                    .unwrap()
                    .id
                    .clone()
            });
            body = body.child(dynamic(move || {
                if !confirm.get() {
                    return row().child(
                        f.button("play-delete", f.w.delete, move || confirm.set(true))
                            .disabled(self.busy),
                    );
                }
                let latest = latest.clone();
                row()
                    .child(text(w.confirm_delete))
                    .child(f.button("play-keep", f.w.cancel, move || confirm.set(false)))
                    .child(
                        f.button("play-confirm-delete", f.w.delete, move || {
                            let id = latest.clone();
                            let access = self.access;
                            self.task(
                                move |state| {
                                    api::profile_delete_unused_at(&id, access, state)?;
                                    api::profile_list(state)
                                },
                                move |profiles| {
                                    self.profile.set(None);
                                    self.profiles.set(profiles);
                                },
                            );
                        })
                        .disabled(self.busy),
                    )
            }));
        }
        body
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
