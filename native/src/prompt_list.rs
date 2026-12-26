use std::{fmt::Write, rc::Rc, sync::LazyLock};

use nsh_core::{
    element::{after_render, modal},
    keymap::{Key, Keystroke},
    prelude::*,
};
use prompthub_core::models::{PromptListItem, PromptPage, PromptType};
use prompthub_native::locale::LibraryText;

use crate::{controls::action, design::Design, library::Session};

crate::catalog!(
    ListText, "list", details, close, kind, text_kind, image_kind, video_kind, updated, uses,
    revision, tags, pinned, favorite, private, locked, row_help,
);

// Only public metadata and an authorized description cross into the cell
// and its disclosure. Never retain a locked description in a view binding.
struct Row {
    id: SharedString,
    title: SharedString,
    description: Option<SharedString>,
    kind: PromptType,
    definition: Option<SharedString>,
    tags: Vec<String>,
    updated: SharedString,
    revision: i64,
    usage: i64,
    pinned: bool,
    favorite: bool,
    private: bool,
    locked: bool,
}

impl From<&PromptListItem> for Row {
    fn from(item: &PromptListItem) -> Self {
        Self {
            id: item.id.clone().into(),
            title: item.title.clone().into(),
            description: item
                .description
                .as_deref()
                .filter(|_| !item.is_locked)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_owned().into()),
            kind: item.prompt_type,
            definition: item.type_definition_id.clone().map(Into::into),
            tags: item.tags.clone(),
            updated: item.updated_at.clone().into(),
            revision: item.current_version,
            usage: item.usage_count,
            pinned: item.is_pinned,
            favorite: item.is_favorite,
            private: item.is_private,
            locked: item.is_locked,
        }
    }
}

impl Row {
    fn kind(&self, words: &ListText) -> &'static str {
        match self.kind {
            PromptType::Text => words.text_kind,
            PromptType::Image => words.image_kind,
            PromptType::Video => words.video_kind,
        }
    }

    fn status(&self, words: &ListText) -> impl Iterator<Item = &'static str> {
        [
            self.locked.then_some(words.locked),
            (self.private && !self.locked).then_some(words.private),
            self.pinned.then_some(words.pinned),
            self.favorite.then_some(words.favorite),
        ]
        .into_iter()
        .flatten()
    }

    fn editable(&self) -> bool {
        !self.locked && self.kind == PromptType::Text
    }

    fn selected(&self, id: Option<&str>) -> bool {
        id == Some(self.id.as_str())
    }

    fn name(&self, words: &ListText, selected: bool, selected_label: &str) -> SharedString {
        let mut name = self.title.to_string();
        for status in self.status(words) {
            write!(name, " · {status}").unwrap();
        }
        if selected {
            write!(name, " · {selected_label}").unwrap();
        }
        name.into()
    }

    fn subtitle(&self, words: &ListText) -> String {
        let mut line = String::new();
        for status in self.status(words) {
            line.push_str(status);
            line.push_str(" · ");
        }
        if let Some(description) = &self.description {
            line.push_str(first_line(description));
        } else {
            line.push_str(self.kind(words));
            if self.tags.is_empty() {
                line.push_str(" · ");
                line.push_str(self.updated.split('T').next().unwrap());
            } else {
                for (index, tag) in self.tags.iter().take(2).enumerate() {
                    line.push_str(if index == 0 { " · " } else { ", " });
                    line.push_str(first_line(tag));
                }
                if self.tags.len() > 2 {
                    write!(line, " +{}", self.tags.len() - 2).unwrap();
                }
            }
        }
        line
    }

    fn metadata(&self, words: &ListText, usage: i64) -> String {
        let mut details = format!(
            "{}: {}\n{}: {}\n{}: {}\n{}: {}",
            words.kind,
            self.kind(words),
            words.updated,
            self.updated,
            words.uses,
            usage,
            words.revision,
            self.revision,
        );
        for status in self.status(words) {
            write!(details, "\n{status}").unwrap();
        }
        if let Some((first, rest)) = self.tags.split_first() {
            write!(details, "\n{}: {first}", words.tags).unwrap();
            for tag in rest {
                write!(details, ", {tag}").unwrap();
            }
        }
        details
    }
}

fn first_line(value: &str) -> &str {
    value
        .split(['\r', '\n', '\u{2028}', '\u{2029}'])
        .next()
        .unwrap()
}

// Indices address this immutable page only. The selection belongs to the
// library, and neither its identity nor the dialog belongs to a recycled cell.
#[derive(Clone, Copy)]
struct ListView {
    session: Stored<Rc<Session>>,
    rows: Stored<Vec<Row>>,
    selected: Signal<Option<String>>,
    details: Signal<Option<usize>>,
    list: ElementRef,
    targets: Stored<Vec<ElementRef>>,
    visible: Stored<Option<(usize, usize)>>,
    pending_focus: Stored<Option<usize>>,
    design: Design,
    words: &'static ListText,
    library: &'static LibraryText,
}

pub fn content(
    page: &PromptPage,
    design: Design,
    language: &'static str,
    selected: Signal<Option<String>>,
    session: Rc<Session>,
) -> AnyElement {
    let count = page.items.len();
    let height = row_height(design);
    let resume = session.resume.replace(None);
    let viewport = session.viewport;
    let previous = resume.map(|r| r.viewport).unwrap_or_default();
    let focus = resume.and_then(|r| r.index);
    let offset = focus.map_or(previous.offset, |i| previous.reveal(i, height));
    viewport.replace(crate::return_point::Viewport { offset, ..previous });
    let state = ListView {
        details: session.details,
        session: stored(session),
        rows: stored(page.items.iter().map(Row::from).collect()),
        selected,
        list: element_ref(),
        targets: stored((0..count).map(|_| element_ref()).collect()),
        visible: stored(None),
        pending_focus: stored(focus),
        design,
        words: ListText::for_tag(language),
        library: LibraryText::for_tag(language),
    };
    let prompts = list(count, move |at| {
        // The binding follows the cell's current position, including its
        // static automation IDs, element refs and both activation targets.
        dynamic(move || {
            let index = at.index();
            let chosen = computed(move || {
                selected.with(|s| state.rows.with(|rows| rows[index].selected(s.as_deref())))
            });
            state
                .rows
                .with(|rows| state.cell(index, &rows[index], height, chosen))
        })
    })
    .key_at(move |index| state.rows.with(|rows| rows[index].id.clone()))
    .element_ref(&state.list)
    .estimated_item_size(px(height))
    .content_offset(point(px(0.), px(offset)))
    .on_scroll(move |event: &ScrollEvent| {
        viewport.replace(crate::return_point::Viewport {
            offset: event.offset.y.0,
            height: event.size.height.0,
        });
    })
    .viewability(Viewability {
        // As in NSH's listbox, tolerate subpixel rounding for focus moves
        // at fractional DPI. This is not a count of fully displayed rows.
        item_visible_threshold: Some(Percentage(0.995)),
        ..Default::default()
    })
    .on_viewable_items_change(move |items: &ViewableItems| {
        state.visible.replace(items.viewable);
        if let Some((first, last)) = items.viewable
            && viewport.get().height == 0.
        {
            viewport.replace(crate::return_point::Viewport {
                offset,
                height: (last + 1 - first) as f32 * height,
            });
        }
        if let Some(index) = state.pending_focus.get()
            && items.indices().contains(&index)
        {
            state.pending_focus.replace(None);
            state.target(index).focus();
        }
    })
    .role(AccessibilityRole::Listbox)
    .label(state.library.titles)
    .test_id("prompt-list")
    .min_h(px(0.))
    .flex_1();
    view()
        .flex_1()
        .min_h(px(0.))
        .child(prompts)
        .child(dynamic(move || {
            state
                .details
                .get()
                .map(|index| state.rows.with(|rows| state.dialog(index, &rows[index])))
        }))
        .into_element()
}

fn row_height(design: Design) -> f32 {
    let inset = if design.compact {
        8.
    } else if design.comfortable {
        16.
    } else {
        12.
    };
    // The title and summary use NSH's 24- and 20-point lines.
    (44. * design.scale / 4.).ceil() * 4. + inset
}

fn navigation_keys() -> impl Iterator<Item = Key> {
    [
        Key::Up,
        Key::Down,
        Key::Home,
        Key::End,
        Key::PageUp,
        Key::PageDown,
    ]
    .into_iter()
}

fn capture(keys: impl Iterator<Item = Key>) -> KeyCapture {
    KeyCapture::keys(keys.map(|key| Keystroke {
        key,
        modifiers: Default::default(),
    }))
}

impl ListView {
    fn target(self, index: usize) -> ElementRef {
        self.targets.with(|targets| targets[index])
    }

    fn select(self, index: usize) {
        let id = self.rows.with(|rows| rows[index].id.clone());
        if self
            .selected
            .with_untracked(|s| s.as_deref() != Some(id.as_str()))
        {
            self.selected.set(Some(id.to_string()));
        }
    }

    fn open(self, index: usize) {
        if self.session.with(|s| s.copy.active()) {
            return;
        }
        self.select(index);
        self.details.set(Some(index));
    }

    fn edit(self, index: usize) {
        if self.session.with(|s| s.copy.active() || s.editor.active()) {
            return;
        }
        if !self.rows.with(|rows| rows[index].editable()) {
            return self.open(index);
        }
        let ids = self
            .rows
            .with(|rows| rows.iter().map(|row| row.id.clone()).collect());
        self.select(index);
        self.details.set(None);
        self.session
            .with(|live| live.edit(index, ids, self.target(index)));
    }

    fn navigate(self, index: usize, event: &KeyEvent) {
        if !event.default_prevented || event.is_composing {
            return;
        }
        let (first, last) = self.visible.get().unwrap_or((index, index));
        let step = (last - first).max(1);
        let end = self.rows.with(|rows| rows.len() - 1);
        let target = match event.key.as_str() {
            "ArrowUp" => index.saturating_sub(1),
            "ArrowDown" => (index + 1).min(end),
            "Home" => 0,
            "End" => end,
            "PageUp" => index.saturating_sub(step),
            "PageDown" => (index + step).min(end),
            "Enter" if !event.repeat && event.modifiers.holds_shortcut() => {
                let (id, locked) = self.rows.with(|rows| {
                    let row = &rows[index];
                    (row.id.clone(), row.locked)
                });
                self.session
                    .with(|s| s.copy.start(id, locked, self.target(index)));
                return;
            }
            "Enter" if !event.repeat => return self.edit(index),
            _ => return,
        };
        self.select(target);
        if (first..=last).contains(&target) {
            self.pending_focus.replace(None);
            self.target(target).focus();
        } else {
            // Home/End can address a cell not yet mounted. Focus it only
            // once the list reports it fully in view.
            self.pending_focus.replace(Some(target));
            let edge = if target < first { 0. } else { 1. };
            self.list
                .scroll_to_index(target as u32, Percentage(edge), px(0.), false);
        }
    }

    fn cell(self, index: usize, row: &Row, height: f32, chosen: Memo<bool>) -> View {
        static ROW_KEYS: LazyLock<KeyCapture> = LazyLock::new(|| {
            let copy = Keystroke::parse_with("mod+enter", cfg!(target_os = "macos"))
                .expect("copy shortcut");
            KeyCapture::keys(
                navigation_keys()
                    .chain([Key::Enter])
                    .map(|key| Keystroke {
                        key,
                        modifiers: Default::default(),
                    })
                    .chain([copy]),
            )
        });
        let colors = self.design.colors;
        let words = self.words;
        let target = self.target(index);
        let main = view()
            .test_id(&format!("prompt-row-{}", row.id))
            .element_ref(&target)
            .on_focus(move || target.set_accessibility_focus())
            .accessible(true)
            .role(AccessibilityRole::Option)
            .label(move || {
                let selected = chosen.get();
                self.rows
                    .with(|rows| rows[index].name(words, selected, self.library.selected))
            })
            .hint(words.row_help)
            .accessibility_state(move || AccessibilityState {
                selected: chosen.get(),
                ..Default::default()
            })
            .focusable(true)
            .capture_keys(ROW_KEYS.clone())
            .on_key_down(move |event: &KeyEvent| self.navigate(index, event))
            .on_press(move || self.select(index))
            .focus_visible(|s| {
                s.outline(px(2.))
                    .outline_offset(px(-4.))
                    .outline_color(rgb(colors.accent))
            })
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden()
            .h_full()
            .pl_5()
            .pr_2()
            .flex_col()
            .justify_center()
            .child(
                text(row.title.clone())
                    .truncate()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .style_when(chosen, |s| s.underline()),
            )
            .child(
                text(row.subtitle(words))
                    .truncate()
                    .text_sm()
                    .tabular_nums()
                    .text_color(rgb(colors.muted)),
            );
        let details = action(
            words.details,
            format!("{}: {}", words.details, row.title),
            colors,
            move || self.open(index),
        )
        .test_id(&format!("prompt-details-{}", row.id))
        .flex_none()
        .border(px(0.));
        view()
            .key(row.id.clone())
            .h(px(height))
            .flex_row()
            .items_center()
            .pr_5()
            .border_b(px(1.))
            .border_color(rgb(colors.line))
            .style_when(chosen, |s| s.bg(rgb(colors.rail)))
            .hover(|s| s.bg(rgb(colors.rail)))
            .child(main)
            .child(details)
            .child(self.session.with(|s| {
                s.copy
                    .button(row.id.clone(), row.title.clone(), row.locked, colors)
            }))
    }

    fn dialog(self, index: usize, row: &Row) -> Dialog {
        let colors = self.design.colors;
        let words = self.words;
        let close = move || {
            let target = self.target(index);
            self.details.set(None);
            after_render(move || target.focus());
        };
        let usage = self
            .session
            .with(|s| s.copy.count(row.id.as_str(), row.usage));
        let body = element_ref();
        let mut fields = scroll()
            .element_ref(&body)
            .flex_1()
            .min_h(px(0.))
            .child(
                text(row.title.clone())
                    .role(AccessibilityRole::Header)
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(text(row.metadata(words, usage)).tabular_nums().mt_3());
        if let Some(id) = row.definition.clone() {
            fields = fields.child(dynamic(move || {
                self.session
                    .with(|s| s.type_name(id.as_str()))
                    .map(|name| text(format!("{}: {name}", words.kind)))
            }));
        }
        if let Some(description) = &row.description {
            fields = fields.child(text(description.clone()).mt_3());
        }
        let mut commands = view().flex_row().flex_wrap().justify_end().gap_2();
        if row.editable() {
            let edit = self.session.with(|s| s.editor.edit_label());
            commands = commands.child(action(edit, edit, colors, move || self.edit(index)));
        }
        let panel = view()
            .test_id(&format!("prompt-info-{}", row.id))
            .role(AccessibilityRole::Dialog)
            .label(format!("{}: {}", words.details, row.title))
            .capture_keys(capture(navigation_keys()))
            .on_key_down(move |event: &KeyEvent| {
                if !event.default_prevented || event.is_composing {
                    return;
                }
                let delta = match event.key.as_str() {
                    "ArrowUp" => -40.,
                    "ArrowDown" => 40.,
                    "PageUp" => -200.,
                    "PageDown" => 200.,
                    "Home" => return body.scroll_to(point(px(0.), px(0.)), false),
                    "End" => return body.scroll_to_end(false),
                    _ => return,
                };
                body.scroll_by(point(px(0.), px(delta)));
            })
            .bg(rgb(colors.sheet))
            .text_color(rgb(colors.ink))
            .text_sm()
            .flex_col()
            .w_full()
            .max_w(px(640.))
            .h_full()
            .max_h(px(480.))
            .border_1()
            .border_color(rgb(colors.muted))
            .p_5()
            .gap_4()
            .child(fields)
            .child(commands.child(action(words.close, words.close, colors, close)));
        modal()
            .animation(ModalAnimation::None)
            .on_cancel(close)
            .child(
                view()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .p_6()
                    .child(panel),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prompthub_core::models::{PromptListItem, PromptType};

    fn item() -> PromptListItem {
        PromptListItem {
            id: "row-7".into(),
            title: "跨语言 · Release notes".into(),
            description: Some("  First line\nSecond line  ".into()),
            prompt_type: PromptType::Text,
            type_definition_id: None,
            tags: vec!["alpha".into(), "beta".into(), "发布".into()],
            folder_id: None,
            is_favorite: false,
            is_pinned: true,
            is_private: false,
            is_locked: false,
            current_version: 9,
            usage_count: 17,
            created_at: "2026-01-01T08:30:00Z".into(),
            updated_at: "2026-05-04T15:20:10Z".into(),
        }
    }

    #[test]
    fn scanning_keeps_one_line_and_disclosure_keeps_every_tag() {
        let words = ListText::for_tag("en");
        let mut item = item();
        let row = Row::from(&item);
        assert_eq!(row.subtitle(words).as_str(), "Pinned · First line");
        item.description = Some(" \r\n ".into());
        let row = Row::from(&item);
        assert_eq!(
            row.subtitle(words).as_str(),
            "Pinned · Text · alpha, beta +1"
        );
        let details = row.metadata(words, row.usage);
        assert!(details.contains("alpha, beta, 发布"));
        assert!(details.contains("2026-05-04T15:20:10Z"));
        assert!(details.contains("Revision: 9"));
        assert!(details.contains("Uses: 17"));
    }

    #[test]
    fn same_title_and_new_position_do_not_transfer_selection() {
        let words = ListText::for_tag("en");
        let first = Row::from(&item());
        let second = Row::from(&PromptListItem {
            id: "row-8".into(),
            is_private: true,
            is_locked: true,
            ..item()
        });
        let selected = Some("row-8");
        for row in [&first, &second, &first] {
            let name = row.name(words, row.selected(selected), "Selected");
            assert!(name.contains("跨语言 · Release notes"));
            assert_eq!(name.contains("Selected"), row.id.as_str() == "row-8");
            assert_eq!(name.contains("Locked"), row.id.as_str() == "row-8");
            assert!(!name.contains("First line"));
        }
    }

    #[test]
    fn locked_row_never_discloses_description_even_if_supplied() {
        let item = PromptListItem {
            is_private: true,
            is_locked: true,
            ..item()
        };
        let row = Row::from(&item);
        let words = ListText::for_tag("en");
        assert_eq!(
            row.subtitle(words),
            "Locked · Pinned · Text · alpha, beta +1"
        );
        assert!(row.description.is_none());
        assert!(!row.metadata(words, row.usage).contains("First line"));
    }
}
