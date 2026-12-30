use std::{rc::Rc, sync::Arc};

use nsh_core::{LiveRegion, prelude::*};
use prompthub_core::commands::settings::settings_list_system_fonts;

use super::{Change, Editor, Item, Stage, Words, flow};
use crate::{
    controls::{action, field, quiet},
    design::{DEFAULT_FONTS, MAX_FONTS, interface_fonts},
};

const PAGE: usize = 6;

#[derive(Clone, Copy)]
pub(super) struct Picker {
    owner: Owner,
    installed: Signal<Option<Vec<String>>>,
    target: Signal<Option<usize>>,
    query: Signal<String>,
    search: ElementRef,
    offset: Signal<usize>,
}

impl Picker {
    pub(super) fn new() -> Self {
        let picker = Self {
            owner: Owner::current(),
            installed: signal(None),
            target: signal(None),
            query: signal(String::new()),
            search: element_ref(),
            offset: signal(0),
        };
        picker.load();
        effect(move || {
            picker.query.with(|_| picker.offset.set(0));
        });
        picker
    }

    fn load(self) {
        self.installed.set(None);
        // Retry replaces its own button immediately; keep the worker owned by the pane.
        self.owner.run(|| {
            spawn(async move {
                let fonts = blocking(settings_list_system_fonts)
                    .await
                    .unwrap_or_default();
                self.installed.set(Some(fonts));
            });
        });
    }

    fn open(self, index: usize) {
        batch(|| {
            self.query.set(String::new());
            self.offset.set(0);
            self.target.set(Some(index));
        });
    }

    pub(super) fn section(self, editor: Rc<Editor>, words: &'static Words) -> View {
        let design = editor.panel.design;
        let status = editor.status;
        // Only a font edit (including Retry) invalidates the index being edited.
        effect(move || {
            status.with(|status| {
                if let Some((change, Stage::Saving)) = status
                    && matches!(change.as_ref(), Change::Fonts(_))
                {
                    self.target.set(None);
                }
            });
        });
        let stack = editor.clone();
        let picker = editor.clone();
        let controls = view()
            .flex_col()
            .gap_4()
            .child(
                view()
                    .bg(move || rgb(design.get().colors.well()))
                    .rounded(px(6.))
                    .p_3()
                    .child(text(words.font_sample).text_size(px(16.))),
            )
            .child(dynamic(move || self.stack(&stack, words)))
            .child(dynamic(move || {
                match self.installed.with(|fonts| fonts.as_ref().map(Vec::len)) {
                    None => Some(
                        view().child(
                            text(words.font_loading)
                                .text_color(move || rgb(design.get().colors.muted))
                                .accessibility_live_region(|| LiveRegion::Polite),
                        ),
                    ),
                    Some(0) => {
                        Item::FontSearch.unavailable(words.font_error);
                        Some(
                            flow()
                                .child(text(words.font_error).role(AccessibilityRole::Alert))
                                .child(action(
                                    words.retry_fonts,
                                    words.retry_fonts,
                                    design,
                                    move || self.load(),
                                )),
                        )
                    }
                    Some(_) => {
                        Item::FontSearch.resolve(move |_| {
                            if self.target.get_untracked().is_none() {
                                self.open(0);
                            }
                            Ok(self.search)
                        });
                        self.target
                            .get()
                            .map(|index| self.results(index, picker.clone(), words))
                    }
                }
            }));
        editor.section(
            crate::workbench::rail::Icon::Fonts,
            words.fonts,
            words.font_hint,
            words,
            controls,
        )
    }

    fn stack(self, editor: &Rc<Editor>, words: &'static Words) -> View {
        let saved = editor.panel.settings.get();
        let stack = interface_fonts(&saved);
        let saving = editor.panel.saving;
        let design = editor.panel.design;
        let mut rows = view().flex_col().gap_4();
        for (index, &name) in stack.iter().enumerate() {
            let label = display_name(name, words);
            let missing = self.installed.with(|installed| {
                name != "System"
                    && installed.as_ref().is_some_and(|list| {
                        !list.is_empty() && !list.iter().any(|font| name.eq_ignore_ascii_case(font))
                    })
            });
            let title = format!("{}. {label}", index + 1);
            let name_line = if missing {
                text(format!("{title} · {}", words.missing))
                    .text_color(move || rgb(design.get().colors.muted))
            } else {
                text(title)
            };
            let replace = action(
                words.replace,
                format!("{}: {label}", words.replace),
                design,
                move || self.open(index),
            )
            .max_w_full()
            .disabled(move || saving.get());
            let mut actions = flow().child(if index == 0 {
                replace.element_ref(&Item::Fonts.target())
            } else {
                replace
            });
            let edit = |caption: &'static str, target: Option<usize>| {
                let editor = editor.clone();
                quiet(caption, format!("{caption}: {label}"), design, move || {
                    let saved = editor.panel.settings.get_untracked();
                    let mut names = interface_fonts(&saved);
                    if let Some(target) = target {
                        names.swap(index, target);
                    } else {
                        names.remove(index);
                    }
                    editor.save(Arc::new(Change::Fonts(
                        names.into_iter().map(str::to_owned).collect(),
                    )));
                })
                .max_w_full()
                .disabled(move || saving.get())
            };
            if index > 0 {
                actions = actions.child(
                    edit(words.earlier, Some(index - 1))
                        .when(index == 1, |v| v.element_ref(&Item::Earlier.target())),
                );
            }
            if index + 1 < stack.len() {
                actions = actions.child(
                    edit(words.later, Some(index + 1))
                        .when(index == 0, |v| v.element_ref(&Item::Later.target())),
                );
            }
            if stack.len() > 1 {
                actions = actions.child(
                    edit(words.remove, None)
                        .when(index == 0, |v| v.element_ref(&Item::RemoveFont.target())),
                );
            }
            rows = rows.child(
                view()
                    .flex_col()
                    .gap_2()
                    .child(name_line.font_weight(FontWeight::SEMIBOLD))
                    .child(actions),
            );
        }
        let mut controls = flow();
        let count = stack.len();
        let hints = super::CopyText::for_tag(editor.panel.language.get());
        if count < 2 {
            for item in [Item::Earlier, Item::Later, Item::RemoveFont] {
                item.unavailable(hints.need_font);
            }
        }
        if count < MAX_FONTS {
            controls = controls.child(
                action(words.add, words.add, design, move || self.open(count))
                    .element_ref(&Item::AddFont.target())
                    .max_w_full()
                    .disabled(move || saving.get()),
            );
        } else {
            Item::AddFont.unavailable(words.font_hint);
        }
        let reset_editor = editor.clone();
        let reset = quiet(words.reset, words.reset, design, move || {
            reset_editor.save(Arc::new(Change::Fonts(
                DEFAULT_FONTS.map(String::from).into(),
            )));
        })
        .disabled(move || saving.get())
        .max_w_full();
        let target = Item::ResetFonts.bind(editor.focus_for(words, words.fonts));
        rows.child(controls.child(reset.element_ref(&target)))
    }

    fn results(self, index: usize, editor: Rc<Editor>, words: &'static Words) -> View {
        let design = editor.panel.design;
        let saved = editor.panel.settings.get_untracked();
        let stack = interface_fonts(&saved);
        let title = match stack.get(index) {
            Some(name) => format!("{}: {}", words.replace, display_name(name, words)),
            None => words.add.to_owned(),
        };
        let search = self.search;
        if !Item::locating() {
            request_animation_frame(move |_| search.focus());
        }
        view()
            .flex_col()
            .gap_2()
            .child(
                flow()
                    .justify_between()
                    .child(text(title).max_w_full().font_weight(FontWeight::SEMIBOLD))
                    .child(quiet(words.cancel, words.cancel, design, move || {
                        self.target.set(None)
                    })),
            )
            .child(
                field(words.search_label, self.query, design)
                    .placeholder(words.search.to_owned())
                    .element_ref(&search),
            )
            .child(dynamic(move || {
                let query = self.query.with(|q| q.trim().to_lowercase());
                let offset = self.offset.get();
                let stack = interface_fonts(&saved);
                let mut more = false;
                let mut any = false;
                let mut row = self.installed.with(|installed| {
                    let mut row = flow();
                    let choices = std::iter::once("System")
                        .chain(installed.iter().flatten().map(String::as_str))
                        .filter(|name| !stack.iter().any(|used| used.eq_ignore_ascii_case(name)))
                        .filter(|name| {
                            query.is_empty()
                                || display_name(name, words).to_lowercase().contains(&query)
                        })
                        .skip(offset)
                        .take(PAGE + 1);
                    for (position, family) in choices.enumerate() {
                        if position == PAGE {
                            more = true;
                            break;
                        }
                        any = true;
                        let label = display_name(family, words);
                        let caption = if index == stack.len() {
                            words.add
                        } else {
                            words.replace
                        };
                        let name = family.to_string();
                        let editor = editor.clone();
                        let saving = editor.panel.saving;
                        row = row.child(
                            action(
                                label.to_owned(),
                                format!("{caption}: {label}"),
                                design,
                                move || {
                                    let saved = editor.panel.settings.get_untracked();
                                    let mut stack = interface_fonts(&saved);
                                    if index == stack.len() {
                                        stack.push(&name);
                                    } else {
                                        stack[index] = &name;
                                    }
                                    editor.save(Arc::new(Change::Fonts(
                                        stack.into_iter().map(str::to_owned).collect(),
                                    )));
                                },
                            )
                            .disabled(move || saving.get())
                            .max_w_full(),
                        );
                    }
                    row
                });
                if !any {
                    row = row.child(
                        text(words.no_fonts).accessibility_live_region(|| LiveRegion::Polite),
                    );
                }
                if offset > 0 {
                    row = row.child(quiet(words.previous, words.previous, design, move || {
                        self.offset.set(offset - PAGE)
                    }));
                }
                if more {
                    row = row.child(quiet(words.next, words.next, design, move || {
                        self.offset.set(offset + PAGE)
                    }));
                }
                row
            }))
    }
}

fn display_name<'a>(family: &'a str, words: &Words) -> &'a str {
    if family == "System" {
        words.system_font
    } else {
        family
    }
}
