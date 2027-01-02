use super::*;
use crate::{
    classification_picker::{
        ClassificationDimension, LibraryCounts, PickerProps, classification_picker,
    },
    editor::session::kind_name,
};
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
        let design = self.design;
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
                    "{}: {} · {}: {} · {}: {}",
                    words.updated,
                    record.updated,
                    words.uses,
                    usage,
                    words.revision,
                    version.get(),
                ))
                .test_id("editor-record")
                .tabular_nums()
                .text_xs()
                .text_color(move || {
                    let c = design.get().colors;
                    rgb(c.panel_caption(c.muted))
                }),
            )
        });
        let mut flags = row();
        for (id, name, flag) in [
            ("editor-pin", l.pin, d.pinned),
            ("editor-favorite", l.favorite, d.favorite),
        ] {
            flags = flags.child(self.chip_toggle(
                id,
                name,
                move || flag.get(),
                move || flag.update(|v| *v = !*v),
            ));
        }
        let flags_section = view()
            .test_id("editor-metadata-flags")
            .min_w(px(0.))
            .flex_col()
            .gap_2()
            .child(self.section_heading(l.flags))
            .child(receipt)
            .child(flags);
        let details_section = view()
            .test_id("editor-metadata-details")
            .min_w(px(0.))
            .flex_col()
            .gap_3()
            .child(self.section_heading(l.details))
            .child(self.field("editor-description", self.w.description, d.description, 72.))
            .child(self.field("editor-notes", l.notes, d.notes, 100.))
            .child(self.field("editor-source", l.source, d.source, 0.));
        let frozen = computed(move || self.status.get().frozen());
        let agent_counts = computed(move || {
            self.counts
                .with(|c| c.as_ref().map(|c| c.agents.clone()).unwrap_or_default())
        });
        let model_counts = computed(move || {
            self.counts
                .with(|c| c.as_ref().map(|c| c.models.clone()).unwrap_or_default())
        });
        let agent_draft = signal(String::new());
        let model_draft = signal(String::new());
        let agent_input = element_ref();
        let model_input = element_ref();
        crate::controls::remember_focus(agent_input);
        crate::controls::remember_focus(model_input);
        let classification_section = view()
            .test_id("editor-metadata-classification")
            .min_w(px(0.))
            .flex_col()
            .gap_2()
            .child(self.section_heading(self.badges.classification_label))
            .child(
                row()
                    .items_start()
                    .gap_3()
                    .child(self.lane().child(classification_picker(PickerProps {
                        dimension: ClassificationDimension::Agent,
                        id_prefix: "editor-meta-agent",
                        design,
                        language: self.language,
                        selected: d.agents,
                        draft_input: agent_draft,
                        mode: None,
                        library_counts: Some(LibraryCounts::Reactive(agent_counts)),
                        disabled: frozen,
                        composing: self.composing,
                        input_ref: agent_input,
                        on_change: None,
                    })))
                    .child(self.lane().child(classification_picker(PickerProps {
                        dimension: ClassificationDimension::Model,
                        id_prefix: "editor-meta-model",
                        design,
                        language: self.language,
                        selected: d.models,
                        draft_input: model_draft,
                        mode: None,
                        library_counts: Some(LibraryCounts::Reactive(model_counts)),
                        disabled: frozen,
                        composing: self.composing,
                        input_ref: model_input,
                        on_change: None,
                    }))),
            );
        let tags_section = view()
            .test_id("editor-metadata-tags")
            .min_w(px(0.))
            .flex_col()
            .gap_2()
            .child(self.references_input("tag", l.tags, d.tags, true));
        let options = signal_with(None, SignalEquals::Never);
        self.run(
            &editor,
            move |state| Ok((prompt_type_list(state)?, folder_list(state)?)),
            move |result| options.set(Some(result)),
        );
        let choices = dynamic(move || {
            options.with(|options| {
                let (types, folders) = match options {
                    None => {
                        return view()
                            .min_w(px(0.))
                            .flex_col()
                            .child(self.muted_note(l.loading));
                    }
                    Some(Err(_)) => {
                        return view()
                            .min_w(px(0.))
                            .flex_col()
                            .child(self.muted_note(l.failed));
                    }
                    Some(Ok(data)) => data,
                };
                let mut list = row().child(self.chip_toggle(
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
                    list = list.child(self.chip_toggle(
                        &format!("editor-folder-{id}"),
                        title,
                        move || {
                            d.folder
                                .with(|value| check.with(|id| value.as_ref() == Some(id)))
                        },
                        move || d.folder.set(Some(id.clone())),
                    ));
                }
                let folder_section = view()
                    .test_id("editor-metadata-folder")
                    .min_w(px(0.))
                    .flex_col()
                    .gap_2()
                    .child(self.section_heading(l.folder))
                    .child(list);
                view()
                    .min_w(px(0.))
                    .flex_col()
                    .gap_4()
                    .child(self.types(editor.clone(), types.clone()))
                    .child(self.divider())
                    .child(folder_section)
            })
        });
        view()
            .test_id("editor-metadata-pane")
            .min_w(px(0.))
            .flex_col()
            .gap_4()
            .child(flags_section)
            .child(self.divider())
            .child(details_section)
            .child(self.divider())
            .child(classification_section)
            .child(self.divider())
            .child(tags_section)
            .child(self.divider())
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
        let mut builtins = self.segmented_track().test_id("editor-type-segmented");
        let mut bases_track = self.segmented_track().test_id("editor-base-segmented");
        for kind in [PromptType::Text, PromptType::Image, PromptType::Video] {
            let wire = kind_name(kind);
            builtins = builtins.child(self.segment(
                &format!("editor-type-{wire}"),
                self.kind(kind),
                move || d.kind.get() == kind && d.custom.with(Option::is_none),
                move || {
                    d.kind.set(kind);
                    d.custom.set(None);
                },
            ));
            bases_track = bases_track.child(self.segment(
                &format!("editor-base-{wire}"),
                self.kind(kind),
                move || base.get() == kind,
                move || base.set(kind),
            ));
        }
        let custom = dynamic(move || {
            let items = types.get();
            if items.is_empty() {
                return None;
            }
            let mut choices = row();
            for (index, item) in items.into_iter().enumerate() {
                let id = stored(item.id);
                choices = choices.child(self.chip_toggle(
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
            Some(choices)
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
        let create_group = view()
            .min_w(px(0.))
            .flex_col()
            .gap_2()
            .pt_2()
            .child(self.field("editor-custom-name", l.custom, name, 0.))
            .child(
                row()
                    .child(self.section_heading(l.base))
                    .child(bases_track)
                    .child(create),
            )
            .child(dynamic(move || error.get().map(crate::editor::announce)));
        view()
            .test_id("editor-metadata-types")
            .min_w(px(0.))
            .flex_col()
            .gap_2()
            .child(self.section_heading(l.kind))
            .child(row().child(builtins))
            .child(custom)
            .child(create_group)
    }

    fn references_input(
        self,
        prefix: &'static str,
        title: &'static str,
        values: Signal<Vec<String>>,
        as_chips: bool,
    ) -> View {
        let design = self.design;
        let entry = signal(String::new());
        let append = move || {
            entry.with_untracked(|s| {
                add_exact_tag(values, s);
            });
            entry.set(String::new());
        };
        let list = dynamic(move || {
            let items = values.get();
            if items.is_empty() {
                return None;
            }
            if as_chips {
                let mut chips = view()
                    .min_w(px(0.))
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_1();
                for (index, item) in items.into_iter().enumerate() {
                    let remove_name = format!("{}: {item}", self.l.remove);
                    let chip = view()
                        .flex_row()
                        .items_center()
                        .max_w_full()
                        .gap_1()
                        .pl_2()
                        .pr_1()
                        .py_1()
                        .rounded(px(6.))
                        .bg(move || {
                            let c = design.get().colors;
                            rgb(if c.high_contrast() { c.sheet } else { c.well() })
                        })
                        .border_1()
                        .border_color(move || {
                            let c = design.get().colors;
                            rgb(if c.high_contrast() { c.edge() } else { c.line })
                        })
                        .child(
                            text(item)
                                .text_xs()
                                .max_w_full()
                                .text_color(move || rgb(design.get().colors.ink)),
                        )
                        .child(
                            view()
                                .test_id(&format!("editor-remove-{prefix}-{index}"))
                                .element_ref(&focus_ref())
                                .accessible(true)
                                .focusable(true)
                                .role(AccessibilityRole::Button)
                                .label(remove_name.clone())
                                .tooltip(rail::tooltip(remove_name, design))
                                .size(px(20.))
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .disabled(move || self.status.get().frozen())
                                .on_press(move || {
                                    if self.live() && !self.composing.get_untracked() {
                                        values.update(|all| {
                                            if index < all.len() {
                                                all.remove(index);
                                            }
                                        });
                                    }
                                })
                                .map(|btn| choice_feedback(btn, design))
                                .child(dynamic(move || {
                                    rail::Icon::Close.small(design.get().colors.muted)
                                })),
                        );
                    chips = chips.child(chip);
                }
                return Some(chips);
            }
            let mut list = view().min_w(px(0.)).flex_col().gap_1();
            for (index, item) in items.into_iter().enumerate() {
                list = list.child(
                    view()
                        .min_w(px(0.))
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .rounded(px(6.))
                        .bg(move || {
                            let c = design.get().colors;
                            rgb(if c.high_contrast() { c.sheet } else { c.well() })
                        })
                        .child(
                            text(item.clone())
                                .text_sm()
                                .flex_1()
                                .min_w(px(0.))
                                .text_color(move || rgb(design.get().colors.ink)),
                        )
                        .child(
                            self.quiet_action(
                                &format!("editor-remove-{prefix}-{index}"),
                                self.l.remove,
                                true,
                                move || {
                                    values.update(|all| {
                                        if index < all.len() {
                                            all.remove(index);
                                        }
                                    })
                                },
                            )
                            .label(format!("{}: {item}", self.l.remove)),
                        ),
                );
            }
            Some(list)
        });
        view()
            .min_w(px(0.))
            .flex_col()
            .gap_2()
            .child(self.section_heading(title))
            .child(
                row()
                    .child(
                        self.input_sized(
                            &format!("editor-{prefix}"),
                            title,
                            entry,
                            InputSizing::SingleLine,
                            false,
                            move |s| entry.set(s.to_owned()),
                        )
                        .flex_1()
                        .min_w(px(140.)),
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
        let mut sections = view()
            .test_id("editor-media-pane")
            .min_w(px(0.))
            .flex_col()
            .gap_4();
        for (i, (video, id, title, values)) in [
            (false, "image", l.image, d.images),
            (true, "video", l.video, d.videos),
        ]
        .into_iter()
        .enumerate()
        {
            if i > 0 {
                sections = sections.child(self.divider());
            }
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
            sections = sections.child(
                view()
                    .min_w(px(0.))
                    .flex_col()
                    .gap_2()
                    .child(self.references_input(id, title, values, false))
                    .child(row().child(load)),
            );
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
        let url_section = view()
            .min_w(px(0.))
            .flex_col()
            .gap_2()
            .child(self.field("editor-image-url", "URL", url, 0.))
            .child(row().child(fetch).child(check))
            .child(dynamic(move || {
                if pending.get() {
                    Some(self.muted_note(l.loading))
                } else {
                    notice.get().map(|msg| text(msg).text_sm())
                }
            }));
        sections.child(self.divider()).child(url_section)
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
