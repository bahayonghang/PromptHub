use super::*;
use crate::editor::session::kind_name;
use prompthub_core::{
    commands::{
        CommandRuntimeState,
        folder::folder_list,
        media::{
            media_image_download, media_image_exists, media_image_save, media_select_paths,
            media_video_exists, media_video_save,
        },
        prompt_type::{prompt_type_create, prompt_type_list},
    },
    models::{PromptType, PromptTypeDefinition},
    services::prompt_type::PromptTypeCreate,
};

// Only the platform file dialog can grant a path to the session. A reference
// typed into a prompt is a name, never permission to copy a local file.
fn import_selected(
    path: std::path::PathBuf,
    video: bool,
    state: &AppState,
    runtime: &CommandRuntimeState,
) -> Result<Vec<String>, AppError> {
    let path = path
        .into_os_string()
        .into_string()
        .map_err(|_| AppError::validation("unsupported path"))?;
    media_select_paths(vec![path.clone()], state, runtime)?;
    if video {
        media_video_save(vec![path], state, runtime)
    } else {
        media_image_save(vec![path], state, runtime)
    }
}

impl Form {
    fn kind(self, kind: PromptType) -> &'static str {
        match kind {
            PromptType::Text => self.l.text_mode,
            PromptType::Image => self.l.image,
            PromptType::Video => self.l.video,
        }
    }

    pub(super) fn metadata(self, editor: Rc<Editor>) -> View {
        let d = self.draft;
        let l = self.l;
        let words = crate::prompt_list::ListText::for_tag(editor.panel.language.get());
        let copy = editor.copy.clone();
        let session = editor.session.borrow();
        let record = session.record;
        let version = session.version;
        drop(session);
        let receipt = dynamic(move || {
            let record = record.get()?;
            let usage = copy.count(&record.id, record.usage);
            Some(
                text(format!(
                    "{}: {}\n{}: {} · {}: {}",
                    words.updated,
                    record.updated,
                    words.uses,
                    usage,
                    words.revision,
                    version.get(),
                ))
                .test_id("editor-record")
                .tabular_nums()
                .text_sm(),
            )
        });
        let mut flags = row();
        for (id, name, flag) in [
            ("editor-pin", l.pin, d.pinned),
            ("editor-favorite", l.favorite, d.favorite),
        ] {
            flags = flags.child(self.choice(
                id,
                name,
                move || flag.get(),
                move || flag.update(|v| *v = !*v),
            ));
        }
        let options = signal_with(None, SignalEquals::Never);
        self.run(
            &editor,
            move |state| Ok((prompt_type_list(state)?, folder_list(state)?)),
            move |result| options.set(Some(result)),
        );
        let choices = dynamic(move || {
            options.with(|options| {
                let (types, folders) = match options {
                    None => return column().child(text(l.loading)),
                    Some(Err(_)) => return column().child(text(l.failed)),
                    Some(Ok(data)) => data,
                };
                let mut list = row().child(self.choice(
                    "editor-root",
                    l.root,
                    move || d.folder.with(Option::is_none),
                    move || d.folder.set(None),
                ));
                for folder in folders {
                    let id = folder.id.clone();
                    let check = id.clone();
                    let mut title = folder.name.clone();
                    let mut parent = folder.parent_id.as_ref();
                    for _ in 0..folders.len() {
                        let Some(ancestor) =
                            parent.and_then(|id| folders.iter().find(|item| item.id == *id))
                        else {
                            break;
                        };
                        title = format!("{} / {title}", ancestor.name);
                        parent = ancestor.parent_id.as_ref();
                    }
                    let check = stored(check);
                    list = list.child(self.choice(
                        &format!("editor-folder-{id}"),
                        title,
                        move || {
                            d.folder
                                .with(|value| check.with(|id| value.as_ref() == Some(id)))
                        },
                        move || d.folder.set(Some(id.clone())),
                    ));
                }
                column()
                    .child(self.types(editor.clone(), types.clone()))
                    .child(label(l.folder))
                    .child(list)
            })
        });
        column()
            .child(receipt)
            .child(flags)
            .child(self.field("editor-description", self.w.description, d.description, 72.))
            .child(self.field("editor-notes", l.notes, d.notes, 100.))
            .child(self.field("editor-source", l.source, d.source, 0.))
            .child(self.references_input("tag", l.tags, d.tags))
            .child(choices)
    }

    fn types(self, editor: Rc<Editor>, initial: Vec<PromptTypeDefinition>) -> View {
        let l = self.l;
        let d = self.draft;
        let types = signal(initial);
        let name = signal(String::new());
        let base = signal(d.kind.get_untracked());
        let error = signal(None::<&'static str>);
        let pending = signal(false);
        let mut builtins = row();
        let mut bases = row().child(label(l.base));
        for kind in [PromptType::Text, PromptType::Image, PromptType::Video] {
            let wire = kind_name(kind);
            builtins = builtins.child(self.choice(
                &format!("editor-type-{wire}"),
                self.kind(kind),
                move || d.kind.get() == kind && d.custom.with(Option::is_none),
                move || {
                    d.kind.set(kind);
                    d.custom.set(None);
                },
            ));
            bases = bases.child(self.choice(
                &format!("editor-base-{wire}"),
                self.kind(kind),
                move || base.get() == kind,
                move || base.set(kind),
            ));
        }
        let custom = dynamic(move || {
            let mut choices = row();
            for (index, item) in types.get().into_iter().enumerate() {
                let id = stored(item.id);
                choices = choices.child(self.choice(
                    &format!("editor-custom-{index}"),
                    format!("{} · {}", item.name, self.kind(item.base_kind)),
                    move || {
                        d.custom
                            .with(|value| id.with(|id| value.as_ref() == Some(id)))
                    },
                    move || {
                        d.kind.set(item.base_kind);
                        d.custom.set(Some(id.get()));
                    },
                ));
            }
            choices
        });
        let create = self
            .button("editor-create-type", l.create_type, move || {
                let input = PromptTypeCreate {
                    name: name.get_untracked(),
                    base_kind: kind_name(base.get_untracked()).into(),
                };
                error.set(None);
                pending.set(true);
                let submitted = input.name.clone();
                let current = editor.clone();
                self.run(
                    &editor,
                    move |state| prompt_type_create(input, state),
                    move |result| {
                        pending.set(false);
                        match result {
                            Ok(item) => {
                                current.session.borrow_mut().catalog_changed();
                                d.kind.set(item.base_kind);
                                d.custom.set(Some(item.id.clone()));
                                types.update(|list| list.push(item));
                                if name.with_untracked(|text| text == &submitted) {
                                    name.set(String::new());
                                }
                            }
                            Err(err) => error.set(Some(match err.code_str() {
                                "CONFLICT" => l.duplicate_type,
                                "VALIDATION" => l.invalid_type,
                                _ => l.failed,
                            })),
                        }
                    },
                );
            })
            .disabled(move || pending.get() || self.status.get().writing());
        column()
            .child(label(l.kind))
            .child(builtins)
            .child(custom)
            .child(self.field("editor-custom-name", l.custom, name, 0.))
            .child(bases.child(create))
            .child(dynamic(move || error.get().map(crate::editor::announce)))
    }

    fn references_input(
        self,
        prefix: &'static str,
        title: &'static str,
        values: Signal<Vec<String>>,
    ) -> View {
        let entry = signal(String::new());
        let append = move || {
            entry.with_untracked(|s| {
                let s = s.trim();
                if !s.is_empty() && !values.with_untracked(|all| all.iter().any(|item| item == s)) {
                    values.update(|all| all.push(s.to_owned()));
                }
            });
            entry.set(String::new());
        };
        let list = dynamic(move || {
            let mut list = column();
            for (index, item) in values.get().into_iter().enumerate() {
                list = list.child(
                    row()
                        .child(text(item.clone()).flex_1().min_w(px(0.)))
                        .child(
                            self.button(
                                &format!("editor-remove-{prefix}-{index}"),
                                self.l.remove,
                                move || {
                                    values.update(|all| {
                                        all.remove(index);
                                    })
                                },
                            )
                            .label(format!("{}: {item}", self.l.remove)),
                        ),
                );
            }
            list
        });
        column()
            .child(
                row()
                    .child(
                        self.field(&format!("editor-{prefix}"), title, entry, 0.)
                            .flex_1(),
                    )
                    .child(self.button(
                        &format!("editor-add-{prefix}"),
                        format!("{}: {title}", self.l.add),
                        append,
                    )),
            )
            .child(list)
    }

    pub(super) fn media(self, editor: Rc<Editor>) -> View {
        let d = self.draft;
        let l = self.l;
        let notice = signal(None::<String>);
        let pending = signal(false);
        let mut controls = column();
        for (video, id, title, values) in [
            (false, "image", l.image, d.images),
            (true, "video", l.video, d.videos),
        ] {
            let pick = editor.clone();
            let load = self
                .button(
                    &format!("editor-choose-{id}"),
                    format!("{}: {title}", l.choose),
                    move || {
                        let answer = nsh_core::element::file_dialog().title(title).open_file();
                        let editor = pick.clone();
                        pending.set(true);
                        spawn(async move {
                            let path = match answer.await {
                                Ok(Some(file)) => file,
                                Ok(None) => {
                                    pending.set(false);
                                    return;
                                }
                                Err(_) => {
                                    pending.set(false);
                                    notice.set(Some(l.media_error.into()));
                                    return;
                                }
                            };
                            if !self.live() {
                                pending.set(false);
                                return;
                            }
                            let runtime = editor.panel.runtime.clone();
                            self.run(
                                &editor,
                                move |state| import_selected(path, video, state, &runtime),
                                move |result| {
                                    pending.set(false);
                                    match result {
                                        Ok(names) => {
                                            values.update(|v| v.extend(names));
                                            notice.set(None);
                                        }
                                        Err(_) => notice.set(Some(l.media_error.into())),
                                    }
                                },
                            );
                        });
                    },
                )
                .disabled(move || pending.get() || self.status.get().writing());
            controls = controls
                .child(self.references_input(id, title, values))
                .child(row().child(load));
        }
        let url = signal(String::new());
        let download = editor.clone();
        let fetch = self
            .button("editor-download", l.download, move || {
                let source = url.get_untracked();
                pending.set(true);
                self.run(
                    &download,
                    move |state| {
                        let runtime = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                            .map_err(|_| AppError::internal("download runtime unavailable"))?;
                        runtime.block_on(media_image_download(source, state))
                    },
                    move |result| {
                        pending.set(false);
                        match result {
                            Ok(name) => {
                                d.images.update(|images| images.push(name));
                                notice.set(None);
                            }
                            Err(_) => notice.set(Some(l.media_error.into())),
                        }
                    },
                );
            })
            .disabled(move || pending.get() || self.status.get().writing());
        let check = self
            .button("editor-check-files", l.check, move || {
                let images = d.images.get_untracked();
                let videos = d.videos.get_untracked();
                pending.set(true);
                self.run(
                    &editor,
                    move |state| {
                        let mut missing = Vec::new();
                        for name in images {
                            if !media_image_exists(name.clone(), state)? {
                                missing.push(name);
                            }
                        }
                        for name in videos {
                            if !media_video_exists(name.clone(), state)? {
                                missing.push(name);
                            }
                        }
                        Ok(missing)
                    },
                    move |result| {
                        pending.set(false);
                        notice.set(Some(match result {
                            Ok(items) => format!(
                                "{}: {}",
                                l.missing,
                                if items.is_empty() {
                                    l.none.into()
                                } else {
                                    items.join(", ")
                                }
                            ),
                            Err(_) => l.media_error.into(),
                        }));
                    },
                );
            })
            .disabled(pending);
        controls
            .child(self.field("editor-image-url", "URL", url, 0.))
            .child(row().child(fetch).child(check))
            .child(dynamic(move || {
                if pending.get() {
                    Some(text(l.loading))
                } else {
                    notice.get().map(text)
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prompthub_core::commands::media::{
        media_image_list, media_image_read, media_video_list, media_video_read,
    };

    #[test]
    fn authoring_uses_session_selected_files_and_core_media_validation() {
        let dir = tempfile::tempdir().unwrap();
        let state = prompthub_native::startup::open(dir.path()).unwrap();
        let runtime = CommandRuntimeState::default();
        let image = dir.path().join("星空.png");
        let video = dir.path().join("Scène.webm");
        std::fs::write(&image, b"invalid").unwrap();
        std::fs::write(&video, b"synthetic video").unwrap();
        assert_eq!(
            import_selected(image.clone(), false, &state, &runtime)
                .unwrap_err()
                .code_str(),
            "VALIDATION"
        );
        assert_eq!(
            import_selected(image.clone(), true, &state, &runtime)
                .unwrap_err()
                .code_str(),
            "VALIDATION"
        );
        assert!(media_image_list(&state).unwrap().is_empty());
        assert!(media_video_list(&state).unwrap().is_empty());
        let bytes = b"\x89PNG\r\n\x1a\nfixture";
        std::fs::write(&image, bytes).unwrap();
        let saved = import_selected(image, false, &state, &runtime).unwrap();
        assert_eq!(media_image_read(saved[0].clone(), &state).unwrap(), bytes);
        assert_eq!(
            media_video_save(vec![video.to_str().unwrap().into()], &state, &runtime)
                .unwrap_err()
                .code_str(),
            "VALIDATION"
        );
        let saved = import_selected(video, true, &state, &runtime).unwrap();
        assert_eq!(
            media_video_read(saved[0].clone(), &state).unwrap(),
            b"synthetic video"
        );
    }
}
