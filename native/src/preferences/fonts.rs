use std::{rc::Rc, sync::Arc};

use nsh_core::{LiveRegion, prelude::*};
use prompthub_core::{commands::settings::settings_list_system_fonts, models::Settings};

use super::{Change, Editor, Words, flow};
use crate::{
    controls::{action, field},
    design::{DEFAULT_FONTS, MAX_FONTS, Palette, interface_fonts},
};

const PAGE: usize = 6;

#[derive(Clone, Copy)]
pub(super) struct Picker {
    owner: Owner,
    installed: Signal<Option<Vec<String>>>,
    target: Signal<Option<usize>>,
    query: Signal<String>,
    offset: Signal<usize>,
}

impl Picker {
    pub(super) fn new() -> Self {
        let picker = Self {
            owner: Owner::current(),
            installed: signal(None),
            target: signal(None),
            query: signal(String::new()),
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

    pub(super) fn section(
        self,
        editor: Rc<Editor>,
        words: &'static Words,
        colors: Palette,
        saved: Rc<Settings>,
    ) -> View {
        let stack = interface_fonts(&saved);
        let saving = editor.panel.saving;
        let mut rows = view()
            .flex_col()
            .gap_3()
            .child(text(words.font_hint).text_color(rgb(colors.muted)))
            .child(text(words.font_sample).text_size(px(16.)));
        for (index, &name) in stack.iter().enumerate() {
            let label = display_name(name, words);
            let saved = saved.clone();
            let name_line = dynamic(move || {
                let fonts = interface_fonts(&saved);
                let name = fonts[index];
                let missing = self.installed.with(|installed| {
                    name != "System"
                        && installed.as_ref().is_some_and(|list| {
                            !list.is_empty()
                                && !list.iter().any(|font| name.eq_ignore_ascii_case(font))
                        })
                });
                let title = format!("{}. {}", index + 1, display_name(name, words));
                if missing {
                    text(format!("{title} · {}", words.missing)).text_color(rgb(colors.muted))
                } else {
                    text(title)
                }
            });
            let replace = action(
                words.replace,
                format!("{}: {label}", words.replace),
                colors,
                move || self.open(index),
            )
            .disabled(move || saving.get());
            let mut actions = flow().child(replace);
            let edit = |caption: &'static str, target: Option<usize>| {
                let editor = editor.clone();
                action(caption, format!("{caption}: {label}"), colors, move || {
                    let saved = editor.panel.settings.get_untracked();
                    let mut names = interface_fonts(&saved);
                    if let Some(target) = target {
                        names.swap(index, target);
                    } else {
                        names.remove(index);
                    }
                    self.target.set(None);
                    editor.save(Arc::new(Change::Fonts(
                        names.into_iter().map(str::to_owned).collect(),
                    )));
                })
                .disabled(move || saving.get())
            };
            if index > 0 {
                actions = actions.child(edit(words.earlier, Some(index - 1)));
            }
            if index + 1 < stack.len() {
                actions = actions.child(edit(words.later, Some(index + 1)));
            }
            if stack.len() > 1 {
                actions = actions.child(edit(words.remove, None));
            }
            rows = rows.child(view().flex_col().gap_1().child(name_line).child(actions));
        }
        let mut controls = flow();
        let count = stack.len();
        if count < MAX_FONTS {
            controls = controls.child(
                action(words.add, words.add, colors, move || self.open(count))
                    .disabled(move || saving.get()),
            );
        }
        let reset_editor = editor.clone();
        let reset = action(words.reset, words.reset, colors, move || {
            self.target.set(None);
            reset_editor.save(Arc::new(Change::Fonts(
                DEFAULT_FONTS.map(String::from).into(),
            )));
        })
        .disabled(move || saving.get())
        .max_w_full();
        rows = rows.child(controls.child(editor.focus_current(words, words.fonts, reset)));
        let picker = editor.clone();
        effect(move || {
            if saving.get() {
                self.target.set(None);
            }
        });
        rows = rows.child(dynamic(move || {
            let status = self.installed.with(|fonts| fonts.as_ref().map(Vec::len));
            match status {
                None => {
                    return view().child(
                        text(words.font_loading).accessibility_live_region(|| LiveRegion::Polite),
                    );
                }
                Some(0) => {
                    return flow()
                        .child(text(words.font_error).role(AccessibilityRole::Alert))
                        .child(action(
                            words.retry_fonts,
                            words.retry_fonts,
                            colors,
                            move || self.load(),
                        ));
                }
                Some(_) => {}
            }
            let Some(index) = self.target.get() else {
                return view();
            };
            self.results(index, picker.clone(), words, colors, saved.clone())
        }));
        editor.section(words.fonts, words, colors, rows)
    }

    fn results(
        self,
        index: usize,
        editor: Rc<Editor>,
        words: &'static Words,
        colors: Palette,
        saved: Rc<Settings>,
    ) -> View {
        let stack = interface_fonts(&saved);
        let title = match stack.get(index) {
            Some(name) => format!("{}: {}", words.replace, display_name(name, words)),
            None => words.add.to_owned(),
        };
        let search = element_ref();
        request_animation_frame(move |_| search.focus());
        view()
            .flex_col()
            .gap_2()
            .child(
                flow()
                    .child(text(title).font_weight(FontWeight::SEMIBOLD))
                    .child(action(words.cancel, words.cancel, colors, move || {
                        self.target.set(None)
                    })),
            )
            .child(
                field(words.search_label, self.query, colors)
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
                                colors,
                                move || {
                                    let saved = editor.panel.settings.get_untracked();
                                    let mut stack = interface_fonts(&saved);
                                    if index == stack.len() {
                                        stack.push(&name);
                                    } else {
                                        stack[index] = &name;
                                    }
                                    self.target.set(None);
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
                    row = row.child(action(words.previous, words.previous, colors, move || {
                        self.offset.set(offset - PAGE)
                    }));
                }
                if more {
                    row = row.child(action(words.next, words.next, colors, move || {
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
