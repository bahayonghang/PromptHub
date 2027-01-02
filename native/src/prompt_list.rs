mod actions;
mod grid;
mod layout;
mod list;

use layout::Geometry;
pub(crate) use layout::{Layout, Position};
use std::{fmt::Write, rc::Rc, sync::LazyLock};

use nsh_core::{
    AccessibilityActionDef, Checked,
    element::{after_render, modal, on_key_with},
    keymap::{Key, Keystroke, Modifiers},
    prelude::*,
};
use prompthub_core::models::{PromptListItem, PromptPage, PromptType};
use prompthub_native::locale::LibraryText;

use crate::{
    classification_badges::{self, BadgeWords},
    controls::{dialog_button, track_focus},
    design::{Design, overlay},
    library::Session,
};

crate::catalog!(
    ListText, "list", info, close, kind, text_kind, image_kind, video_kind, updated, uses,
    revision, tags, pinned, favorite, private, locked, row_help, info_help, unlock, compact,
    toggle,
);

pub(crate) fn kind_label(kind: PromptType, language: &'static str) -> &'static str {
    let words = ListText::for_tag(language);
    match kind {
        PromptType::Text => words.text_kind,
        PromptType::Image => words.image_kind,
        PromptType::Video => words.video_kind,
    }
}

pub(crate) struct DetailLabels {
    pub kind: &'static str,
    pub revision: &'static str,
    pub uses: &'static str,
    pub tags: &'static str,
    pub locked: &'static str,
    pub private: &'static str,
    pub pinned: &'static str,
    pub favorite: &'static str,
}

pub(crate) fn detail_labels(language: &'static str) -> DetailLabels {
    let words = ListText::for_tag(language);
    DetailLabels {
        kind: words.kind,
        revision: words.revision,
        uses: words.uses,
        tags: words.tags,
        locked: words.locked,
        private: words.private,
        pinned: words.pinned,
        favorite: words.favorite,
    }
}

// Only public metadata and an authorized description cross into the cell
// and its disclosure. Never retain a locked description in a view binding.
#[derive(Clone)]
struct Row {
    id: SharedString,
    title: SharedString,
    description: Option<SharedString>,
    kind: PromptType,
    definition: Option<SharedString>,
    tags: Vec<String>,
    agents: Vec<String>,
    models: Vec<String>,
    updated: SharedString,
    deleted_at: Option<SharedString>,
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
            agents: item.agents.clone(),
            models: item.models.clone(),
            updated: item.updated_at.clone().into(),
            deleted_at: item.deleted_at.clone().map(Into::into),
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
    fn deleted_date(&self) -> Option<&str> {
        self.deleted_at
            .as_deref()
            .map(|value| value.split('T').next().unwrap_or(value))
    }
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
        !self.locked
    }

    fn selected(&self, id: Option<&str>) -> bool {
        id == Some(self.id.as_str())
    }

    fn name(&self, words: &ListText, action: &str, selected: Option<&str>) -> SharedString {
        let mut name = format!("{} · {action}", self.title);
        for status in self.status(words) {
            write!(name, " · {status}").unwrap();
        }
        if let Some(label) = selected {
            write!(name, " · {label}").unwrap();
        }
        name.into()
    }

    fn subtitle(&self, words: &ListText, custom: Option<&str>, include_text: bool) -> String {
        let mut line = String::new();
        if let Some(description) = &self.description {
            if let Some(name) = custom {
                line.push_str(first_line(name));
                line.push_str(" · ");
            }
            line.push_str(first_line(description));
        } else {
            let label = custom.map(first_line).or_else(|| {
                (include_text || self.kind != PromptType::Text).then(|| self.kind(words))
            });
            if let Some(label) = label {
                line.push_str(label);
            }
            if self.tags.is_empty() {
                if !line.is_empty() {
                    line.push_str(" · ");
                }
                line.push_str(self.updated.split('T').next().unwrap_or_default());
            } else {
                for (index, tag) in self.tags.iter().take(2).enumerate() {
                    if index == 0 {
                        if !line.is_empty() {
                            line.push_str(" · ");
                        }
                    } else {
                        line.push_str(", ");
                    }
                    line.push_str(first_line(tag));
                }
                if self.tags.len() > 2 {
                    write!(line, " +{}", self.tags.len() - 2).unwrap();
                }
            }
        }
        line
    }

    fn visible_subtitle(&self, words: &ListText, custom: Option<&str>) -> String {
        self.subtitle(words, custom, false)
    }

    fn accessible_subtitle(&self, words: &ListText, custom: Option<&str>) -> String {
        self.subtitle(words, custom, true)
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

// The adapter counts clicks by pointer location. A virtualized list must
// additionally require the same mounted body and the same selection mode.
#[derive(Clone, Copy, Default)]
struct BodyClicks {
    first: Option<Body>,
    down: Option<(Body, Point<Points>)>,
}

#[derive(Clone, Copy, PartialEq)]
struct Body {
    index: usize,
    node: nsh_core::NodeId,
    batch: bool,
}

impl BodyClicks {
    fn moved(self, point: Point<Points>) -> bool {
        self.down.is_some_and(|(_, start)| {
            (start.x.0 - point.x.0).abs() > 4. || (start.y.0 - point.y.0).abs() > 4.
        })
    }
}

// Indices address this immutable page only. The selection belongs to the
// library, and neither its identity nor the dialog belongs to a recycled cell.
#[derive(Clone, Copy)]
pub(crate) struct Cursor {
    pub(crate) index: usize,
    action: Option<actions::Action>,
}

impl Cursor {
    fn body(index: usize) -> Self {
        Self {
            index,
            action: None,
        }
    }
}

#[derive(Clone, Copy)]
struct ListView {
    session: Stored<Rc<Session>>,
    rows: Stored<Vec<Row>>,
    selected: Signal<Option<String>>,
    details: Signal<Option<SharedString>>,
    list: ElementRef,
    list_focused: Stored<bool>,
    targets: Stored<Vec<ElementRef>>,
    visible: Stored<Option<(usize, usize)>>,
    pending_focus: Stored<Option<usize>>,
    cursor: Stored<Option<Cursor>>,
    restoring_action: Option<(usize, actions::Action, ElementRef)>,
    clicks: Stored<BodyClicks>,
    design: Design,
    geometry: Geometry,
    badges_on_summary: Memo<bool>,
    words: &'static ListText,
    badge_words: &'static BadgeWords,
    library: &'static LibraryText,
    in_trash: bool,
}

pub fn content(
    page: &PromptPage,
    design: Design,
    language: &'static str,
    selected: Signal<Option<String>>,
    session: Rc<Session>,
    in_trash: bool,
) -> AnyElement {
    let count = page.items.len();
    let resume = session.resume.replace(None);
    let viewport = session.viewport;
    let cursor = session.row_cursor;
    let position = session.reading_position;
    let mut history = position.get();
    let zoom = history.remount(design.scale, resume.is_some());
    position.replace(history);
    if !zoom {
        viewport.replace(resume.map(|r| r.viewport).unwrap_or_default());
        cursor.replace(resume.and_then(|r| r.index).map(Cursor::body));
    }
    let details = session.details;
    let mode = session.layout;
    let width = session.pane_width;
    let available = signal(viewport.get().height);
    let has_badges = page
        .items
        .iter()
        .any(|item| !item.agents.is_empty() || !item.models.is_empty());
    let geometry = computed(move || {
        Geometry::new(mode.get(), design, width.get(), has_badges).fit(design, available.get())
    });
    let badges_on_summary = computed(move || {
        let pane = width.get();
        if pane <= 0. {
            return false;
        }
        let stacked = pane < 400. * design.scale;
        let reading_budget = if stacked {
            (pane - 48.).max(0.)
        } else {
            (pane - 40. - 80. * design.scale - 2. * actions::BUTTON - 32.)
                .clamp(0., 640. * design.scale)
        };
        reading_budget < 460. * design.scale
    });
    let zoom_focus = stored(zoom && session.row_focused_since_scroll.get());
    let list = element_ref();
    let list_focused = track_focus(list);
    let rows = stored(page.items.iter().map(Row::from).collect::<Vec<_>>());

    let visible = session.viewable;
    let session = stored(session);
    let words = ListText::for_tag(language);
    let badge_words = BadgeWords::for_tag(language);
    let library = LibraryText::for_tag(language);
    // The projection and its owner outlive the particular cell arrangement.
    // Selection is sampled only on reflow, never a reason to rebuild the list.
    dynamic(move || {
        let geometry = geometry.get();
        let mut history = position.get();
        // An explicit viewport-only resume preserves selection without
        // stealing focus. A resize must also leave other controls alone.
        let restore = match history.layout() {
            None => resume.is_none_or(|r| r.index.is_some()),
            Some(layout) => {
                zoom_focus.replace(false) || layout != geometry.layout || list_focused.get()
            }
        };
        let focus = if restore {
            cursor.get().map(|c| c.index).or_else(|| {
                selected.with_untracked(|id| {
                    let id = id.as_deref()?;
                    rows.with(|rows| rows.iter().position(|row| row.selected(Some(id))))
                })
            })
        } else {
            None
        };
        let previous = viewport.get();
        let offset = history.switch(geometry, previous, count, focus);
        position.replace(history);
        let current = crate::return_point::Viewport { offset, ..previous };
        viewport.replace(current);
        let focus =
            focus.filter(|i| current.height == 0. || geometry.reveal(current, *i) == offset);
        visible.replace(None);
        let state = ListView {
            details,
            session,
            rows,
            selected,
            list,
            list_focused,
            targets: stored((0..count).map(|_| element_ref()).collect()),
            visible,
            pending_focus: stored(focus),
            // Only the requested action needs a stable ref before its virtual
            // cell mounts. All other buttons keep their cell-local refs.
            restoring_action: focus.filter(|_| !in_trash).and_then(|index| {
                Some((index, cursor.get()?.action?, crate::controls::focus_ref()))
            }),
            clicks: stored(BodyClicks::default()),
            cursor,
            design,
            geometry,
            badges_on_summary,
            words,
            badge_words,
            library,
            in_trash,
        };
        // NSH does not report another viewability change when both layouts
        // fit the whole page. Give an already-mounted target focus in the
        // same frame; the viewability callback covers a recycled target.
        if let Some(index) = focus {
            after_render(move || {
                let target = state.focus_target(index);
                if state.pending_focus.get() == Some(index) && target.node().is_some() {
                    state.pending_focus.replace(None);
                    target.focus_in_place();
                }
            });
        }
        state.mount(count, viewport, offset, available)
    })
    .into_element()
}

impl ListView {
    fn mount(
        self,
        count: usize,
        viewport: Stored<crate::return_point::Viewport>,
        offset: f32,
        available: Signal<f32>,
    ) -> AnyElement {
        let state = self;
        let selected = self.selected;
        let height = self.geometry.height;
        let initial_focus = stored(self.pending_focus.get());
        let prompts = list(count, move |at| {
            // The binding follows the cell's current position, including its
            // static automation IDs, element refs and both activation targets.
            dynamic(move || {
                let index = at.index();
                let chosen = computed(move || {
                    state.rows.with(|rows| {
                        let row = &rows[index];
                        state.session.with(|s| {
                            if s.organize.batch.get() {
                                s.organize.contains(&row.id)
                            } else {
                                selected.with(|s| row.selected(s.as_deref()))
                            }
                        })
                    })
                });
                state
                    .rows
                    .with(|rows| state.cell(index, &rows[index], chosen))
            })
        })
        .key_at(move |index| state.rows.with(|rows| rows[index].id.clone()))
        .element_ref(&state.list)
        .estimated_item_size(px(height))
        .columns(state.geometry.columns as u32)
        .content_offset(point(px(0.), px(offset)))
        .on_scroll(move |event: &ScrollEvent| {
            let previous = viewport.get();
            let offset = event.offset.y.0;
            if offset != previous.offset {
                state.clicks.replace(BodyClicks::default());
                state.session.with(|s| {
                    s.row_focused_since_scroll.set(false);
                    s.dismiss_context_menu(true);
                });
                viewport.replace(crate::return_point::Viewport { offset, ..previous });
            }
        })
        .viewability(Viewability {
            // As in NSH's listbox, tolerate subpixel rounding for focus moves
            // at fractional DPI. This is not a count of fully displayed rows.
            item_visible_threshold: Some(Percentage(0.995)),
            ..Default::default()
        })
        .on_viewable_items_change(move |items: &ViewableItems| {
            state.visible.replace(items.viewable);
            if let Some(index) = state.pending_focus.get()
                && items.indices().contains(&index)
            {
                state.pending_focus.replace(None);
                state.focus_target(index).focus_in_place();
            }
        })
        .role(if state.geometry.grid() {
            AccessibilityRole::Grid
        } else {
            AccessibilityRole::Listbox
        })
        .label(state.library.titles)
        .test_id(if state.geometry.grid() {
            "prompt-grid"
        } else {
            "prompt-list"
        })
        .min_h(px(0.))
        .flex_1();
        view()
            .flex_1()
            .min_h(px(0.))
            .when(state.geometry.grid(), |viewport| {
                let material = state.session.with(|s| s.panel.host.material);
                viewport.bg(move || material.get().background(state.design.colors.window()))
            })
            .text_color(rgb(state.design.colors.ink))
            .on_layout(move |bounds: &Bounds<Points>| {
                let previous = viewport.get();
                let mut current = crate::return_point::Viewport {
                    height: bounds.size.height.0,
                    ..previous
                };
                // A column change can remount the list before the new height
                // arrives, briefly clearing focus while the cursor transfers.
                let focus = initial_focus.replace(None).or_else(|| {
                    state
                        .cursor
                        .get()
                        .filter(|_| state.list_focused.get())
                        .map(|c| c.index)
                });
                if current.height < previous.height
                    && let Some(index) = focus
                    && state.geometry.reveal(previous, index) == previous.offset
                {
                    current.offset = state.geometry.reveal(current, index);
                    if current.offset != previous.offset {
                        state
                            .list
                            .scroll_to(point(px(0.), px(current.offset)), false);
                    }
                }
                viewport.replace(current);
                available.set(current.height);
            })
            .key(if state.geometry.grid() {
                "grid-cells"
            } else {
                "list-cells"
            })
            .child(prompts)
            .child(dynamic(move || {
                let id = state.details.get()?;
                state.rows.with(|rows| {
                    rows.iter()
                        .enumerate()
                        .find(|(_, row)| row.locked && row.id == id)
                        .map(|(index, row)| state.dialog(index, row))
                })
            }))
            .into_element()
    }
}

fn default_action() -> Vec<AccessibilityActionDef> {
    vec![AccessibilityActionDef {
        name: "activate".into(),
        label: None,
    }]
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

// NSH also turns Shift+Enter and Shift+Space into Press, which loses
// repeat and composition state. Handle all four strokes before that fallback.
fn activation_keys() -> impl Iterator<Item = Keystroke> {
    [Key::Enter, Key::Char(' ')].into_iter().flat_map(|key| {
        [false, true].map(|shift| Keystroke {
            key,
            modifiers: Modifiers {
                shift,
                ..Default::default()
            },
        })
    })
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

    fn actions_busy(self) -> bool {
        self.session
            .with(|s| s.saving_favorite().get() || s.copy.active())
    }

    fn focus_target(self, index: usize) -> ElementRef {
        if let Some((row, action, target)) = self.restoring_action
            && row == index
            && self.cursor.get().and_then(|c| c.action) == Some(action)
        {
            // Sample availability at focus delivery without remounting on busy changes.
            let busy = untracked(|| self.actions_busy());
            let locked = self.rows.with(|rows| rows[index].locked);
            if !action.disabled(busy, locked) {
                return target;
            }
        }
        self.target(index)
    }

    fn remember_cursor(self, cursor: Cursor) {
        self.cursor.replace(Some(cursor));
        self.session.with(|s| s.row_focused_since_scroll.set(true));
    }

    fn select(self, index: usize) {
        self.remember_cursor(Cursor::body(index));
        let id = self.rows.with(|rows| rows[index].id.clone());
        if self
            .selected
            .with_untracked(|s| s.as_deref() != Some(id.as_str()))
        {
            self.selected.set(Some(id.to_string()));
        }
    }

    fn current(self, index: usize) -> bool {
        self.rows.with(|rows| {
            self.session.with(|s| {
                s.published_in_trash() == self.in_trash && s.accepts_row(index, &rows[index].id)
            })
        })
    }

    fn focus_body(self, index: usize) {
        self.select(index);
        self.pending_focus.replace(None);
        self.target(index).focus();
    }

    fn activate(self, index: usize) {
        if !self.current(index) {
            return;
        }
        if self.session.with(|s| s.organize.batch.get_untracked()) {
            self.focus_body(index);
            self.rows.with(|rows| {
                let row = &rows[index];
                self.session
                    .with(|s| s.organize.toggle(&row.id, row.revision));
            });
            return;
        }
        if self.session.with(|s| s.favorite_pending()) {
            return;
        }
        self.select(index);
        let origin = self.target(index);
        if self.in_trash {
            let (ids, title) = self.rows.with(|rows| {
                (
                    rows.iter().map(|row| row.id.clone()).collect(),
                    rows[index].title.clone(),
                )
            });
            self.session
                .with(|live| live.open_trash_detail(index, ids, origin, title));
            return;
        }
        if !self.rows.with(|rows| rows[index].editable()) {
            self.details
                .set(Some(self.rows.with(|rows| rows[index].id.clone())));
            return;
        }
        let ids = self
            .rows
            .with(|rows| rows.iter().map(|row| row.id.clone()).collect());
        self.session.with(|live| live.edit(index, ids, origin));
    }

    fn menu_target(self, index: usize) -> Option<crate::library::context_menu::PromptMenuTarget> {
        if !self.current(index) {
            return None;
        }
        let target = self.target(index);
        self.rows.with(|rows| {
            let row = rows.get(index)?;
            Some(crate::library::context_menu::PromptMenuTarget {
                index,
                id: row.id.clone(),
                title: row.title.clone(),
                revision: row.revision,
                favorite: row.favorite,
                locked: row.locked,
                in_trash: self.in_trash,
                agents: row.agents.clone(),
                models: row.models.clone(),
                ids: rows.iter().map(|item| item.id.clone()).collect(),
                target,
            })
        })
    }

    fn open_menu_pointer(self, index: usize, event: &ContextMenuEvent) {
        if let Some(target) = self.menu_target(index) {
            self.session
                .with(|s| s.open_prompt_menu(target, event.page_position));
        }
    }

    fn open_menu_keyboard(self, index: usize) {
        if let Some(target) = self.menu_target(index) {
            self.session.with(|s| s.open_prompt_menu_at_element(target));
        }
    }

    fn navigate(self, index: usize, event: &KeyEvent) {
        if event.is_composing || !self.current(index) {
            return;
        }
        if crate::library::filters::is_context_key(event) {
            self.open_menu_keyboard(index);
            return;
        }
        if !event.default_prevented {
            return;
        }
        self.clicks.replace(BodyClicks::default());
        let (first, last) = self.visible.get().unwrap_or((index, index));
        let end = self.rows.with(|rows| rows.len() - 1);
        let target = match event.key.as_str() {
            "f" | "F" if !event.repeat && !event.modifiers.holds_shortcut() => {
                if self.in_trash {
                    return;
                }
                // Tab moves focus without selecting. A keyboard mutation must
                // follow its target rather than the last pointer selection.
                self.select(index);
                self.favorite(index);
                return;
            }
            "Enter" if !event.repeat && event.modifiers.holds_shortcut() => {
                if self.in_trash {
                    return;
                }
                return self.copy(index, self.target(index));
            }
            "Enter" | " " if !event.repeat => {
                if (event.key.as_str() == "Enter" && !event.modifiers.shift)
                    || self.session.with(|s| s.organize.batch.get_untracked())
                {
                    self.activate(index);
                }
                return;
            }
            key => match self.geometry.destination(key, index, end, (first, last)) {
                Some(target) => target,
                None => return,
            },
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

    fn copy(self, index: usize, target: ElementRef) {
        if self.in_trash || !self.current(index) || self.session.with(|s| s.favorite_pending()) {
            return;
        }
        self.rows.with(|rows| {
            let row = &rows[index];
            self.session
                .with(|s| s.copy.start(row.id.clone(), row.locked, target));
        });
    }

    fn favorite(self, index: usize) {
        if self.in_trash || !self.current(index) {
            return;
        }
        self.clicks.replace(BodyClicks::default());
        self.rows.with(|rows| {
            let row = &rows[index];
            self.session
                .with(|s| s.favorite(row.id.clone(), !row.favorite, row.locked));
        });
    }

    fn cell_frame(self, index: usize, row: &Row, chosen: Memo<bool>) -> View {
        let colors = self.design.colors;
        // UIA sends both Select and Invoke as AccessKit Click. An Option
        // owns selection only; its separate Button can always expose Invoke.
        view()
            .test_id(&format!("prompt-cell-{}", row.id))
            .role(AccessibilityRole::Option)
            .label(row.title.clone())
            .accessibility_state(move || AccessibilityState {
                selected: self
                    .selected
                    .with(|id| self.rows.with(|rows| rows[index].selected(id.as_deref()))),
                ..Default::default()
            })
            .accessibility_actions(default_action())
            .on_accessibility_action(move |action: &str| {
                if action == "activate" && self.current(index) {
                    self.focus_body(index);
                }
            })
            .border_color(rgb(colors.line))
            .hover(|s| {
                s.border_color(rgb(colors.edge())).bg(move || {
                    rgb(if chosen.get() {
                        colors.rail
                    } else if colors.high_contrast() {
                        colors.sheet
                    } else {
                        colors.hover()
                    })
                })
            })
            .style_when(chosen, |s| s.bg(rgb(colors.rail)))
    }

    fn cell(self, index: usize, row: &Row, chosen: Memo<bool>) -> View {
        static ROW_KEYS: LazyLock<KeyCapture> = LazyLock::new(|| {
            let copy = Keystroke::parse_with("mod+enter", cfg!(target_os = "macos"))
                .expect("copy shortcut");
            let menu = Keystroke {
                key: Key::F(10),
                modifiers: Modifiers {
                    shift: true,
                    ..Default::default()
                },
            };
            KeyCapture::keys(
                navigation_keys()
                    .chain([Key::Char('f'), Key::Left, Key::Right])
                    .map(|key| Keystroke {
                        key,
                        modifiers: Default::default(),
                    })
                    .chain(activation_keys())
                    .chain([copy, menu]),
            )
        });
        let colors = self.design.colors;
        let words = self.words;
        let target = self.target(index);
        crate::controls::remember_focus(target);
        let grid = self.geometry.grid();
        let prefix = if grid { "prompt-card" } else { "prompt-row" };
        let help = self.session.with(|s| {
            format!(
                "{} {} · {}",
                s.grid_words().shortcut,
                s.copy.words().copy,
                nsh_core::element::key_label("mod+enter")
            )
        });
        let batch = self.session.with(|s| s.organize.batch);
        let batch_help = self.session.with(|s| s.organization_words().toggle_help);
        let id = row.id.clone();
        let initial = row.usage;
        let locked = row.locked;
        let trash_words = self.session.with(|s| s.trash_words());
        let open = if self.in_trash {
            trash_words.view_details
        } else if locked {
            words.info
        } else {
            self.session.with(|s| s.editor.edit_label())
        };
        let usage = computed(move || self.session.with(|s| s.copy.count(&id, initial)));
        let busy = computed(move || self.actions_busy());
        let mounted = move || {
            Some(Body {
                index,
                node: target.node()?,
                batch: batch.get_untracked(),
            })
        };
        let badge_tooltip =
            classification_badges::summary_text(&row.agents, &row.models, self.badge_words)
                .map(SharedString::from);
        let mut main = view()
            .test_id(&format!("{prefix}-{}", row.id))
            .element_ref(&target)
            .on_focus(move || {
                self.remember_cursor(Cursor::body(index));
                target.set_accessibility_focus();
            })
            .accessible(true)
            .role(AccessibilityRole::Button)
            .accessibility_actions(default_action())
            .on_accessibility_action(move |action: &str| {
                if action == "activate" {
                    self.activate(index);
                }
            })
            .label(move || {
                let action = if batch.get() { words.toggle } else { open };
                let selected = chosen.get().then_some(self.library.selected);
                self.rows
                    .with(|rows| rows[index].name(words, action, selected))
            })
            .hint(move || {
                if busy.get() {
                    return format!("{}: {}", words.uses, usage.get());
                }
                let primary = if batch.get() {
                    batch_help
                } else if self.in_trash {
                    trash_words.row_help
                } else if locked {
                    words.info_help
                } else {
                    words.row_help
                };
                let count = format!("{}: {} · {primary}", words.uses, usage.get());
                if locked || self.in_trash {
                    count
                } else {
                    format!("{count} {help}")
                }
            })
            .accessibility_state(move || AccessibilityState {
                checked: batch.get().then(|| {
                    if chosen.get() {
                        Checked::True
                    } else {
                        Checked::False
                    }
                }),
                ..Default::default()
            })
            .focusable(true)
            .capture_keys(ROW_KEYS.clone())
            .on_key_down(move |event: &KeyEvent| self.navigate(index, event))
            .on_press_down(move |e: &PressEvent| {
                self.clicks.replace(BodyClicks {
                    down: mounted().map(|body| (body, e.page_position)),
                    first: self.clicks.get().first.filter(|_| e.clicks == 2),
                });
            })
            .on_mouse_move(move |e: &MouseEvent| {
                if self.clicks.get().moved(e.page_position) {
                    self.clicks.replace(BodyClicks::default());
                }
            })
            .on_press(move |e: &PressEvent| {
                let previous = self.clicks.replace(BodyClicks::default());
                let Some((body, _)) = previous.down else {
                    return;
                };
                if e.clicks == 0
                    || mounted() != Some(body)
                    || previous.moved(e.page_position)
                    || (e.clicks == 2 && previous.first == Some(body))
                {
                    return;
                }
                if e.clicks == 1 {
                    self.clicks.replace(BodyClicks {
                        first: Some(body),
                        down: None,
                    });
                }
                self.activate(index);
            })
            // Reserve the press edge inside the existing eight-unit inset.
            // It stays visible alongside keyboard focus in monochrome.
            .pr_1()
            .border_r(px(4.))
            .border_color(AdaptiveColor::TRANSPARENT)
            .active(|s| {
                s.border_color(rgb(colors.focus()))
                    .bg(rgb(colors.rail))
                    .outline(px(1.))
                    .outline_offset(px(-1.))
                    .outline_color(rgb(colors.focus()))
            })
            .focus_visible(|s| {
                s.outline(px(2.))
                    .outline_offset(px(-2.))
                    .outline_color(rgb(colors.focus()))
            })
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden()
            .style_when(grid, |s| s.rounded_t(px(6.)))
            .map(|body| crate::workbench::rail::highlight(body, chosen, colors))
            .pl(px(if grid { 12. } else { 20. }))
            .map(|s| {
                if grid {
                    s.flex_row_reverse()
                } else {
                    s.flex_row()
                }
            })
            .items_center()
            .gap_2()
            .child(dynamic(move || {
                batch.get().then(|| {
                    view()
                        .test_id(
                            &self
                                .rows
                                .with(|rows| format!("prompt-check-{}", rows[index].id)),
                        )
                        .map(|s| if grid { s.self_start().mt_2() } else { s })
                        .size(px(24. * self.design.scale))
                        .flex_none()
                        .border_1()
                        .rounded(px(4.))
                        .border_color(rgb(colors.edge()))
                        .style_when(chosen, |s| {
                            s.bg(rgb(colors.accent)).border_color(rgb(colors.accent))
                        })
                        .items_center()
                        .justify_center()
                        .child(dynamic(move || {
                            chosen.get().then(|| {
                                crate::workbench::rail::Icon::Check.draw(colors.on_accent())
                            })
                        }))
                })
            }));
        if let Some(tip) = badge_tooltip {
            main = main.tooltip(crate::workbench::rail::tooltip(tip, colors));
        }
        let frame = self
            .cell_frame(index, row, chosen)
            .on_context_menu(move |event: &ContextMenuEvent| self.open_menu_pointer(index, event));
        let actions = (!self.in_trash).then(|| self.actions(index, row, busy));
        if grid {
            self.grid_card(row, main, frame, usage, actions)
        } else {
            self.list_row(main, row, usage, frame, actions)
        }
    }

    fn dialog(self, index: usize, row: &Row) -> Dialog {
        let words = self.words;
        let host = self.session.with(|s| s.panel.host);
        let close = move || {
            if host.covers_content() {
                return;
            }
            let origin = self.target(index);
            self.details.set(None);
            self.session
                .with(|s| crate::return_point::Invoker::Control(origin).restore(s.search_field));
        };
        let usage = self
            .session
            .with(|s| s.copy.count(row.id.as_str(), row.usage));
        let definition = row.definition.clone().map(|id| {
            dynamic(move || {
                self.session
                    .with(|s| s.type_name(id.as_str()))
                    .map(|name| text(format!("{}: {name}", words.kind)))
            })
            .into_element()
        });
        self.session
            .with(|s| info(&s.panel, row, usage, definition, close))
    }
}

pub(crate) fn locked_info(
    owner: &crate::controls::Panel,
    item: &PromptListItem,
    close: impl Fn() + Copy + 'static,
) -> Dialog {
    info(owner, &Row::from(item), item.usage_count, None, close)
}

fn info(
    owner: &crate::controls::Panel,
    row: &Row,
    usage: i64,
    definition: Option<AnyElement>,
    close: impl Fn() + Copy + 'static,
) -> Dialog {
    let design = owner.design;
    let colors = design.get().colors;
    let host = owner.host;
    let language = owner.language.get();
    let words = ListText::for_tag(language);
    let badge_words = BadgeWords::for_tag(language);
    let body = element_ref();
    let mut metadata = view()
        .flex_col()
        .flex_none()
        .gap_2()
        .rounded(px(6.))
        .bg(rgb(colors.well()))
        .p_3()
        .mt_4()
        .child(text(row.metadata(words, usage)).tabular_nums());
    if let Some(definition) = definition {
        metadata = metadata.child(definition);
    }
    if let Some(badges) = classification_badges::full_group(
        &format!("prompt-info-badges-{}", row.id),
        &row.agents,
        &row.models,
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
    let fields = scroll()
        .element_ref(&body)
        .flex_1()
        .min_h(px(0.))
        .child(
            text(row.title.clone())
                .role(AccessibilityRole::Header)
                .flex_none()
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(metadata)
        .child(text(words.unlock).text_base().mt_4());
    let commands = view().flex_row().flex_none().justify_end();
    effect(move || {
        if host.active() {
            on_key_with(
                "escape",
                prompthub_native::routes::modal_keys(),
                move |_| close(),
            );
        }
    });
    let dismiss = crate::controls::focus_ref();
    after_render(move || dismiss.focus());
    let panel = overlay(colors)
        .test_id(&format!("prompt-info-{}", row.id))
        .role(AccessibilityRole::Dialog)
        .label(format!("{}: {}", words.info, row.title))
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
        .text_color(rgb(colors.ink))
        .text_sm()
        .flex_col()
        .w_full()
        .max_w(px(640.))
        .h_full()
        .max_h(px(480.))
        .p_6()
        .gap_4()
        .child(fields)
        .child(
            commands.child(
                dialog_button(words.close, colors, false, close)
                    .test_id("prompt-info-close")
                    .element_ref(&dismiss),
            ),
        );
    let backdrop = owner.blocking(panel, move || host.active());
    modal()
        .animation(ModalAnimation::None)
        .close_on_escape(false)
        .close_on_backdrop_press(false)
        .on_cancel(close)
        .child(backdrop.p_6())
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
            agents: vec![],
            models: vec![],
            folder_id: None,
            is_favorite: false,
            is_pinned: true,
            is_private: false,
            is_locked: false,
            current_version: 9,
            usage_count: 17,
            created_at: "2026-01-01T08:30:00Z".into(),
            updated_at: "2026-05-04T15:20:10Z".into(),
            deleted_at: None,
        }
    }

    #[test]
    fn scanning_keeps_one_line_and_disclosure_keeps_every_tag() {
        let words = ListText::for_tag("en");
        let mut item = item();
        let row = Row::from(&item);
        assert_eq!(row.visible_subtitle(words, None), "First line");
        assert_eq!(row.accessible_subtitle(words, None), "First line");
        assert_eq!(
            row.visible_subtitle(words, Some("Analysis")),
            "Analysis · First line"
        );
        assert_eq!(
            row.accessible_subtitle(words, Some("Analysis")),
            "Analysis · First line"
        );
        item.description = Some(" \r\n ".into());
        let row = Row::from(&item);
        assert_eq!(row.visible_subtitle(words, None), "alpha, beta +1");
        assert_eq!(
            row.accessible_subtitle(words, None),
            "Text · alpha, beta +1"
        );
        assert_eq!(
            row.visible_subtitle(words, Some("Analysis")),
            "Analysis · alpha, beta +1"
        );
        assert_eq!(
            row.accessible_subtitle(words, Some("Analysis")),
            "Analysis · alpha, beta +1"
        );
        let no_tags = Row::from(&PromptListItem {
            tags: vec![],
            ..item.clone()
        });
        assert_eq!(no_tags.visible_subtitle(words, None), "2026-05-04");
        assert_eq!(
            no_tags.accessible_subtitle(words, None),
            "Text · 2026-05-04"
        );
        for (kind, label) in [(PromptType::Image, "Image"), (PromptType::Video, "Video")] {
            let media = Row::from(&PromptListItem {
                prompt_type: kind,
                tags: vec![],
                ..item.clone()
            });
            let expected = format!("{label} · 2026-05-04");
            assert_eq!(media.visible_subtitle(words, None), expected);
            assert_eq!(media.accessible_subtitle(words, None), expected);
        }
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
            let name = row.name(words, "Open", row.selected(selected).then_some("Selected"));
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
        assert_eq!(row.visible_subtitle(words, None), "alpha, beta +1");
        assert_eq!(
            row.accessible_subtitle(words, None),
            "Text · alpha, beta +1"
        );
        assert!(row.description.is_none());
        assert!(!row.metadata(words, row.usage).contains("First line"));
    }
}
