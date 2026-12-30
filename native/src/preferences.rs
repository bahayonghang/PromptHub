use std::{rc::Rc, sync::Arc};

use nsh_core::{Checked, LiveRegion, prelude::*};
use prompthub_core::{
    commands::settings::{settings_get, settings_update},
    error::AppError,
    models::Settings,
    state::AppState,
};
use serde_json::json;

use crate::{
    controls::{FocusMemory, FocusStop, Panel, action, focus_ref, quiet, switch_track},
    design::{ACCENTS, Appearance, Design},
    window::{BackdropPreference, Material},
    workbench::rail::Icon,
};

#[cfg(all(test, windows))]
mod faces;
mod fonts;
pub(crate) mod index;
pub(crate) mod local;
use index::{CopyText, Item};
use prompthub_native::routes::Location;

crate::catalog!(
    Words,
    "preferences",
    language,
    en,
    zh,
    zh_tw,
    ja,
    fr,
    de,
    es,
    auto_save,
    launch,
    launch_hint,
    minimized,
    on,
    off,
    family,
    native_glass,
    prompt_hub,
    catppuccin,
    claude,
    mode,
    system,
    light,
    dark,
    variant,
    frappe,
    macchiato,
    mocha,
    accent,
    fluent_hint,
    backdrop,
    backdrop_hint,
    backdrop_acrylic,
    backdrop_mica,
    backdrop_mica_alt,
    backdrop_solid,
    acrylic,
    mica,
    mica_alt,
    solid,
    material_inactive,
    material_contrast,
    material_transparency,
    material_effects,
    unsupported,
    material_failed,
    rosewater,
    flamingo,
    pink,
    mauve,
    red,
    maroon,
    peach,
    yellow,
    green,
    teal,
    sky,
    sapphire,
    blue,
    lavender,
    violet,
    size,
    small,
    normal,
    large,
    extra_large,
    density,
    compact,
    standard,
    comfortable,
    fonts,
    font_hint,
    font_sample,
    system_font,
    missing,
    earlier,
    later,
    remove,
    replace,
    add,
    reset,
    search,
    search_label,
    no_fonts,
    font_loading,
    font_error,
    retry_fonts,
    previous,
    next,
    cancel,
    saving,
    saved,
    failed,
    retry,
    retry_label,
    window_zoom,
    window_contrast,
);

impl Words {
    fn accents(&self) -> [&'static str; 15] {
        [
            self.rosewater,
            self.flamingo,
            self.pink,
            self.mauve,
            self.red,
            self.maroon,
            self.peach,
            self.yellow,
            self.green,
            self.teal,
            self.sky,
            self.sapphire,
            self.blue,
            self.lavender,
            self.violet,
        ]
    }

    fn material(&self, material: Material) -> &'static str {
        match material {
            Material::Acrylic => self.acrylic,
            Material::Mica => self.mica,
            Material::MicaAlt => self.mica_alt,
            Material::Solid => self.solid,
            Material::Inactive => self.material_inactive,
            Material::HighContrast => self.material_contrast,
            Material::TransparencyOff => self.material_transparency,
            Material::EffectsOff => self.material_effects,
            Material::Unsupported => self.unsupported,
            Material::Failed => self.material_failed,
        }
    }
}

#[derive(Clone, PartialEq)]
enum Change {
    Language(&'static str),
    AutoSave(bool),
    Launch(bool),
    Minimized(bool),
    Family(&'static str),
    Mode(&'static str),
    Variant(&'static str),
    Accent(&'static str),
    Backdrop(&'static str),
    Size(&'static str),
    Density(&'static str),
    Fonts(Vec<String>),
}

impl Change {
    fn title(&self, words: &Words) -> &'static str {
        match self {
            Self::Language(_) => words.language,
            Self::AutoSave(_) => words.auto_save,
            Self::Launch(_) => words.launch,
            Self::Minimized(_) => words.minimized,
            Self::Family(_) => words.family,
            Self::Mode(_) => words.mode,
            Self::Variant(_) => words.variant,
            Self::Accent(_) => words.accent,
            Self::Backdrop(_) => words.backdrop,
            Self::Size(_) => words.size,
            Self::Density(_) => words.density,
            Self::Fonts(_) => words.fonts,
        }
    }

    fn save(&self, state: &AppState) -> Result<Settings, AppError> {
        let patch = match self {
            Self::Language(value) => json!({"language": value}),
            Self::AutoSave(value) => json!({"autoSave": value}),
            Self::Launch(value) => json!({"launchAtStartup": value}),
            Self::Minimized(value) => json!({"minimizeOnLaunch": value}),
            Self::Family(_) | Self::Mode(_) => {
                // Setting themeFamily retires implicit legacy flavor selection.
                // Pin its mode and variant only when they aren't explicit yet.
                let current = settings_get(state)?;
                let effective = Appearance::from_settings(&current);
                let mut patch = match self {
                    Self::Family(family) => json!({"themeFamily": family}),
                    Self::Mode(mode) => json!({"theme": mode}),
                    _ => unreachable!(),
                };
                if current.theme_family.as_deref() != Some(effective.family) {
                    if matches!(self, Self::Mode(_)) {
                        patch["themeFamily"] = json!(effective.family);
                    } else if current.theme != effective.mode {
                        patch["theme"] = json!(effective.mode);
                    }
                    if current.catppuccin_dark_variant.is_none() {
                        patch["catppuccinDarkVariant"] = json!(effective.variant);
                    }
                }
                patch
            }
            Self::Variant(value) => json!({"catppuccinDarkVariant": value}),
            Self::Accent(value) => json!({"accentColor": value}),
            Self::Backdrop(value) => json!({"windowBackdrop": value}),
            Self::Size(value) => json!({"fontScale": value}),
            Self::Density(value) => json!({"density": value}),
            Self::Fonts(stack) => json!({"interfaceFontStack": stack}),
        };
        settings_update(&patch, state)
    }
}

/// A workbench command, not an appearance-pane draft. The window retains
/// both the write and its failure announcement if the user changes routes.
pub(crate) fn toggle_mode(panel: &Panel, failed: Signal<bool>) {
    let saving = panel.saving;
    if saving.get_untracked() {
        return;
    }
    let settings = panel.settings;
    let colors = panel.design.get_untracked().colors;
    let dark = match settings.with_untracked(|s| Appearance::from_settings(s).mode) {
        "dark" => true,
        "light" => false,
        _ => colors.sheet < colors.ink,
    };
    let change = Change::Mode(if dark { "light" } else { "dark" });
    let state = panel.state.clone();
    failed.set(false);
    saving.set(true);
    panel.owner.run(|| {
        spawn(async move {
            let result = blocking(move || change.save(&state)).await;
            batch(|| {
                saving.set(false);
                match result {
                    Ok(Ok(saved)) => settings.set(Rc::new(saved)),
                    _ => failed.set(true),
                }
            });
        });
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Saving,
    Saved,
    Failed,
}

type Status = Signal<Option<(Arc<Change>, Stage)>>;

// The setting can finish after General has unmounted. Retain only the
// receipt, never the old controls or their focus targets.
#[derive(Clone, Copy)]
pub(crate) struct GeneralReceipts {
    auto_save: Status,
    language: Status,
}

impl GeneralReceipts {
    pub(crate) fn new() -> Self {
        Self {
            auto_save: signal(None),
            language: signal(None),
        }
    }

    pub(crate) fn pending_notice(self, panel: Panel) -> Option<View> {
        let words = Words::for_tag(panel.language.get());
        let mut notices = None;
        for (status, title) in [
            (self.auto_save, words.auto_save),
            (self.language, words.language),
        ] {
            if status.with_untracked(|s| matches!(s, Some((_, Stage::Saving | Stage::Failed)))) {
                let editor = Editor::with_status(panel.clone(), status);
                let notice = flow()
                    .px_4()
                    .child(heading(title))
                    .child(editor.feedback(title, words));
                notices = Some(
                    notices
                        .unwrap_or_else(|| view().flex_col().gap_1())
                        .child(notice),
                );
            }
        }
        notices
    }
}

struct Editor {
    panel: Panel,
    status: Status,
    focus: ElementRef,
    owner: Owner,
    memory: Option<FocusMemory>,
}

impl Editor {
    fn new(panel: Panel) -> Rc<Self> {
        Self::with_status(panel, signal(None))
    }

    fn with_status(panel: Panel, status: Status) -> Rc<Self> {
        Rc::new(Self {
            panel,
            status,
            focus: focus_ref(),
            owner: Owner::current(),
            memory: use_context(),
        })
    }

    fn save(&self, change: Arc<Change>) {
        let Panel {
            owner,
            settings,
            saving,
            ref state,
            ..
        } = self.panel;
        if saving.get_untracked() {
            return;
        }
        let status = self.status;
        let pane = self.owner;
        let focus = self.focus;
        let memory = self.memory;
        let state = state.clone();
        batch(|| {
            saving.set(true);
            status.set(Some((change.clone(), Stage::Saving)));
        });
        // The workspace owns delivery, not the button or the current route.
        owner.run(|| {
            spawn(async move {
                let request = change.clone();
                let result = blocking(move || request.save(&state)).await;
                let mut restore = false;
                batch(|| {
                    saving.set(false);
                    if let Ok(Ok(saved)) = result {
                        restore = status.try_set(Some((change, Stage::Saved)));
                        settings.set(Rc::new(saved));
                    } else {
                        status.try_set(Some((change, Stage::Failed)));
                    }
                });
                if restore && pane.is_live() {
                    nsh_core::element::after_render(move || {
                        // Only replace a focus target lost to the remount. A
                        // still-mounted target belongs to the user's newer input.
                        if pane.is_live()
                            && focus.node().is_some()
                            && !memory
                                .and_then(|m| m.0.get())
                                .is_some_and(FocusStop::mounted)
                        {
                            focus.focus();
                        }
                    });
                }
            });
        });
    }

    fn section(
        self: &Rc<Self>,
        icon: Icon,
        title: &'static str,
        detail: &'static str,
        words: &'static Words,
        controls: View,
    ) -> View {
        row(self.panel.design, icon, title, detail, controls).child(self.feedback(title, words))
    }

    fn feedback(self: &Rc<Self>, title: &'static str, words: &'static Words) -> AnyElement {
        let editor = self.clone();
        let design = self.panel.design;
        dynamic(move || {
            let (change, stage) = editor.status.get()?;
            if change.title(words) != title {
                return None;
            }
            let feedback = match stage {
                Stage::Saving => words.saving,
                Stage::Saved => words.saved,
                Stage::Failed => words.failed,
            };
            let mut message = text(feedback);
            if let (Change::AutoSave(enabled), Stage::Saved) = (change.as_ref(), stage) {
                message = message.test_id(if *enabled {
                    "autosave-saved-on"
                } else {
                    "autosave-saved-off"
                });
            }
            let mut row = flow().child(
                message
                    .role(AccessibilityRole::Status)
                    .text_color(move || {
                        let c = design.get().colors;
                        rgb(match stage {
                            Stage::Saving => c.muted,
                            Stage::Saved => c.accent,
                            Stage::Failed => c.ink,
                        })
                    })
                    .accessibility_live_region(|| LiveRegion::Polite),
            );
            if stage == Stage::Failed {
                let retry = editor.clone();
                let saving = editor.panel.saving;
                row = row.child(
                    action(words.retry, words.retry_label, design, move || {
                        retry.save(change.clone())
                    })
                    .disabled(move || saving.get())
                    .accessibility_state(move || AccessibilityState {
                        disabled: saving.get(),
                        ..Default::default()
                    }),
                );
            }
            Some(row)
        })
        .into_element()
    }

    fn focus_for(&self, words: &Words, title: &str) -> ElementRef {
        let current = self.status.with_untracked(|s| {
            s.as_ref()
                .is_some_and(|(change, _)| change.title(words) == title)
        });
        if current { self.focus } else { focus_ref() }
    }

    fn choices(
        self: &Rc<Self>,
        (item, icon, title, detail): (Item, Icon, &'static str, &'static str),
        words: &'static Words,
        current: &str,
        options: impl IntoIterator<Item = (&'static str, &'static str)>,
        change: fn(&'static str) -> Change,
    ) -> View {
        let saving = self.panel.saving;
        let mut targets = Vec::new();
        let row = flow().children(options.into_iter().map(|(value, label)| {
            let chosen = current == value;
            let editor = self.clone();
            let change = Arc::new(change(value));
            let control = choice(
                label,
                format!("{title}: {label}"),
                self.panel.design,
                chosen,
                move || editor.save(change.clone()),
            )
            .disabled(move || saving.get())
            .accessibility_state(move || AccessibilityState {
                pressed: Some(if chosen {
                    Checked::True
                } else {
                    Checked::False
                }),
                disabled: saving.get(),
                ..Default::default()
            });
            let target = if chosen {
                self.focus_for(words, title)
            } else {
                focus_ref()
            };
            item.remember(target, Some(label));
            targets.push((label, chosen, target));
            control.element_ref(&target)
        }));
        item.resolve(move |hit| {
            let choice = targets
                .iter()
                .find(|(label, _, _)| *label == hit.detail)
                .or_else(|| targets.iter().find(|(_, selected, _)| *selected))
                .expect("Appearance always has a selected value");
            Ok(choice.2)
        });
        self.section(icon, title, detail, words, row)
    }

    fn switch(
        self: &Rc<Self>,
        (item, icon, title, detail): (Item, Icon, &'static str, &'static str),
        words: &'static Words,
        enabled: bool,
        change: Change,
    ) -> View {
        let saving = self.panel.saving;
        let editor = self.clone();
        let change = Arc::new(change);
        let toggle = switch_button(
            title,
            words,
            self.panel.design,
            enabled,
            move || saving.get(),
            move || editor.save(change.clone()),
        );
        let toggle = toggle.element_ref(&item.bind(self.focus_for(words, title)));
        let toggle = match item {
            Item::AutoSave => toggle.test_id("settings-auto-save"),
            Item::Launch => toggle.test_id("settings-launch"),
            Item::Minimized => toggle.test_id("settings-minimized"),
            _ => unreachable!(),
        };
        row(self.panel.design, icon, title, detail, toggle).child(self.feedback(title, words))
    }

    fn body(&self) -> View {
        let design = self.panel.design;
        view()
            .flex_col()
            .flex_none()
            .min_w(px(0.))
            .gap(move || px(if design.get().comfortable { 12. } else { 8. }))
    }
}

/// The parent has already removed the rail, divider and detail padding.
/// Change only geometry: fields, scroll owners and tab order stay mounted.
pub(crate) fn groups(design: Memo<Design>, sections: impl IntoIterator<Item = View>) -> View {
    const GAP: f32 = 24.;
    let available = signal(0.);
    let column = computed(move || {
        let width = available.get();
        let half = (width - GAP) / 2.;
        // Reserve a readable label and a control well at the current text
        // scale. Inside a section, flex wrap uses the actual shaped widths.
        if half >= 448. * design.get().scale.max(1.) {
            half.floor()
        } else {
            width
        }
    });
    view()
        .flex_row()
        .flex_wrap()
        .flex_none()
        .items_start()
        .min_w(px(0.))
        .gap(px(GAP))
        .on_layout(move |bounds: &Bounds<Points>| available.set(bounds.size.width.0))
        .children(sections.into_iter().map(move |section| {
            view()
                .flex_col()
                .flex_none()
                .w(move || px(column.get()))
                .child(section.max_w(move || px(720. * design.get().scale.max(1.))))
        }))
}

pub(crate) fn group(design: Memo<Design>, title: impl IntoReactive<SharedString>) -> View {
    view()
        .flex_col()
        .flex_none()
        .min_w(px(0.))
        .gap_2()
        .border_t_1()
        .border_color(move || rgb(design.get().colors.line))
        .pt_3()
        .child(
            text(title)
                .role(AccessibilityRole::Header)
                .text_size(px(18.))
                .font_weight(FontWeight::SEMIBOLD),
        )
}

/// Flex wrapping measures the actual control, including the active font.
/// A wide group takes the next line rather than squeezing the description.
pub(crate) fn row(
    design: Memo<Design>,
    icon: Icon,
    title: &'static str,
    detail: &'static str,
    controls: View,
) -> View {
    view()
        .flex_col()
        .flex_none()
        .min_w(px(0.))
        .min_h(px(64.))
        .py_2()
        .child(
            flow()
                .gap_3()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .flex_1()
                        .min_w(move || px((208. * design.get().scale).min(360.)))
                        .max_w_full()
                        .child(dynamic(move || icon.draw(design.get().colors.ink)))
                        .child(
                            view()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.))
                                .gap_1()
                                .child(heading(title))
                                .child(
                                    text(detail).text_color(move || rgb(design.get().colors.muted)),
                                ),
                        ),
                )
                .child(controls.max_w_full()),
        )
}

fn heading(title: &'static str) -> Text {
    text(title)
        .role(AccessibilityRole::Header)
        .max_w_full()
        .text_size(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
}

fn flow() -> View {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .min_w(px(0.))
        .gap_2()
}

fn choice(
    caption: impl IntoReactive<SharedString>,
    label: String,
    design: Memo<Design>,
    chosen: bool,
    press: impl Fn() + 'static,
) -> View {
    action(caption, label, design, press)
        .max_w_full()
        .map(|item| crate::workbench::rail::marked(item, move || chosen, design))
}

fn switch_button(
    title: &'static str,
    words: &'static Words,
    design: Memo<Design>,
    enabled: bool,
    disabled: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    quiet(
        if enabled { words.on } else { words.off },
        title,
        design,
        press,
    )
    .flex_row()
    .gap_2()
    .role(AccessibilityRole::Switch)
    .disabled(disabled)
    .accessibility_state(move || AccessibilityState {
        checked: Some(if enabled {
            Checked::True
        } else {
            Checked::False
        }),
        disabled: disabled(),
        ..Default::default()
    })
    .child(switch_track(design, enabled))
}

fn language_picker(
    editor: &Rc<Editor>,
    language: &str,
    w: &'static Words,
    hint: &'static str,
) -> View {
    let design = editor.panel.design;
    let saving = editor.panel.saving;
    let open = signal(false);
    let options = [
        ("en", w.en),
        ("zh", w.zh),
        ("zh-TW", w.zh_tw),
        ("ja", w.ja),
        ("fr", w.fr),
        ("de", w.de),
        ("es", w.es),
    ];
    let current = options
        .iter()
        .position(|(code, _)| *code == language)
        .expect("normalized locale");
    let targets = options.map(|_| focus_ref());
    Item::Language.resolve(move |hit| {
        open.set(true);
        Ok(targets[options
            .iter()
            .position(|(_, name)| *name == hit.detail)
            .unwrap_or(current)])
    });
    let label = options[current].1;
    let button = editor.focus_for(w, w.language);
    let toggle = action(label, w.language, design, move || open.update(|v| *v = !*v))
        .element_ref(&button)
        .hint(label)
        .test_id("settings-language")
        .flex_row()
        .gap_2()
        .accessibility_state(move || AccessibilityState {
            expanded: Some(open.get()),
            ..Default::default()
        })
        .child(dynamic(move || Icon::Chevron.draw(design.get().colors.ink)));
    let picker = editor.clone();
    row(design, Icon::Language, w.language, hint, toggle)
        .child(dynamic(move || {
            open.get().then(|| {
                flow()
                    .pt_3()
                    .children(options.into_iter().enumerate().map(|(i, (code, name))| {
                        let editor = picker.clone();
                        choice(
                            name,
                            format!("{}: {name}", w.language),
                            design,
                            current == i,
                            move || {
                                if current == i {
                                    open.set(false);
                                    button.focus();
                                } else {
                                    editor.save(Arc::new(Change::Language(code)));
                                }
                            },
                        )
                        .element_ref(&targets[i])
                        .test_id(&format!("settings-language-{code}"))
                        .disabled(saving)
                        .accessibility_state(move || AccessibilityState {
                            selected: current == i,
                            disabled: saving.get(),
                            ..Default::default()
                        })
                    }))
            })
        }))
        .child(editor.feedback(w.language, w))
}

pub(crate) fn general(
    panel: Panel,
    receipts: GeneralReceipts,
    surface: crate::library::Surface,
    editor: Rc<crate::editor::Editor>,
) -> AnyElement {
    let design = panel.design;
    let (window, tools) = crate::system::sections(panel.clone());
    let updates = crate::updates::section(panel.clone(), editor);
    let auto_save = Editor::with_status(panel.clone(), receipts.auto_save);
    let language_editor = Editor::with_status(panel.clone(), receipts.language);
    let language = panel.language;
    let settings = panel.settings;
    let enabled = computed(move || settings.with(|s| s.auto_save));
    let editing = dynamic(move || {
        let language = language.get();
        let words = Words::for_tag(language);
        let t = CopyText::for_tag(language);
        let auto_save = auto_save.clone();
        language_editor
            .body()
            .child(language_picker(
                &language_editor,
                language,
                words,
                t.language_hint,
            ))
            .child(dynamic(move || {
                auto_save.switch(
                    (Item::AutoSave, Icon::Save, words.auto_save, t.auto_hint),
                    words,
                    enabled.get(),
                    Change::AutoSave(!enabled.get()),
                )
            }))
    });
    let launch = computed(move || {
        settings.with(|s| {
            (
                s.launch_at_startup.unwrap_or(false),
                s.minimize_on_launch.unwrap_or(false),
            )
        })
    });
    let editor = Editor::new(panel);
    let startup = dynamic(move || {
        let words = Words::for_tag(language.get());
        let (start, minimized) = launch.get();
        let t = CopyText::for_tag(language.get());
        editor
            .body()
            .child(editor.switch(
                (Item::Launch, Icon::Launch, words.launch, words.launch_hint),
                words,
                start,
                Change::Launch(!start),
            ))
            .child(editor.switch(
                (
                    Item::Minimized,
                    Icon::Minimize,
                    words.minimized,
                    t.minimized_hint,
                ),
                words,
                minimized,
                Change::Minimized(!minimized),
            ))
    });
    groups(
        design,
        [
            group(design, move || surface.copy().editing)
                .test_id("settings-editing")
                .child(editing),
            group(design, move || surface.copy().updates)
                .test_id("settings-version")
                .child(updates),
            group(design, move || surface.copy().startup)
                .test_id("settings-startup")
                .child(startup)
                .child(window)
                .child(surface.window_controls())
                // Mode and tray changes replace the window actions, not Quit.
                .child(dynamic(move || {
                    let copy = surface.copy();
                    row(
                        design,
                        Icon::Quit,
                        copy.quit_label,
                        CopyText::for_tag(language.get()).quit_hint,
                        action(copy.quit, copy.quit_label, design, move || surface.quit())
                            .test_id("window-quit")
                            .element_ref(&Item::Quit.target()),
                    )
                })),
            group(design, move || surface.copy().system)
                .test_id("settings-tools")
                .child(tools),
        ],
    )
    .into_element()
}

const ZOOM_LEVELS: [(u16, &str); 4] = [(100, "100%"), (125, "125%"), (150, "150%"), (200, "200%")];

fn reading_controls(
    panel: &Panel,
    words: &'static Words,
    zoom_target: ElementRef,
    contrast_target: ElementRef,
) -> View {
    let reading = panel.reading;
    let selected = reading.get();
    let t = CopyText::for_tag(panel.language.get());
    let targets = Item::Zoom.choice_targets(&ZOOM_LEVELS, selected.percent, zoom_target);
    Item::Contrast.bind(contrast_target);
    let zoom = ZOOM_LEVELS
        .into_iter()
        .zip(targets)
        .map(|((percent, label), target)| {
            let chosen = selected.percent == percent;
            choice(
                label,
                format!("{}: {label}", words.window_zoom),
                panel.design,
                chosen,
                move || {
                    reading.update(|options| options.percent = percent);
                    nsh_core::element::after_render(move || zoom_target.focus());
                },
            )
            .element_ref(&target)
            .accessibility_state(AccessibilityState {
                selected: chosen,
                ..Default::default()
            })
        });
    let switch = switch_button(
        words.window_contrast,
        words,
        panel.design,
        selected.contrast,
        || false,
        move || {
            reading.update(|options| options.contrast = !options.contrast);
            nsh_core::element::after_render(move || contrast_target.focus());
        },
    )
    .element_ref(&contrast_target);
    view()
        .flex_col()
        .gap_3()
        .child(row(
            panel.design,
            Icon::Zoom,
            words.window_zoom,
            t.zoom_hint,
            flow().children(zoom),
        ))
        .child(row(
            panel.design,
            Icon::Contrast,
            words.window_contrast,
            t.contrast_hint,
            switch,
        ))
}

pub fn appearance(panel: Panel) -> AnyElement {
    let editor = Editor::new(panel);
    let fonts = fonts::Picker::new();
    let zoom_target = focus_ref();
    let contrast_target = focus_ref();
    dynamic(move || {
        let words = Words::for_tag(editor.panel.language.get());
        let reading = editor.clone();
        let choices = editor.clone();
        let design = editor.panel.design;
        let copy = prompthub_native::locale::LibraryText::for_tag(editor.panel.language.get());
        // Keep the picker and its native text session outside both changing groups.
        groups(
            design,
            [
                group(design, copy.reading)
                    .child(dynamic(move || {
                        reading_controls(&reading.panel, words, zoom_target, contrast_target)
                    }))
                    .child(fonts.section(editor.clone(), words)),
                group(design, copy.style)
                    .child(dynamic(move || appearance_choices(&choices, words))),
            ],
        )
    })
    .into_element()
}

fn appearance_choices(editor: &Rc<Editor>, words: &'static Words) -> View {
    let saved = editor.panel.settings.get();
    let design = editor.panel.design;
    let selected = Appearance::from_settings(&saved);
    let t = CopyText::for_tag(editor.panel.language.get());
    let mut body = editor
        .body()
        .child(editor.choices(
            (
                Item::Family,
                Icon::Destination(Location::Appearance),
                words.family,
                t.family_hint,
            ),
            words,
            selected.family,
            [
                ("airy-glass", words.native_glass),
                ("prompthub", words.prompt_hub),
                ("catppuccin", words.catppuccin),
                ("claude", words.claude),
            ],
            Change::Family,
        ))
        .child(editor.choices(
            (Item::Mode, Icon::ColorMode, words.mode, t.mode_hint),
            words,
            selected.mode,
            [
                ("system", words.system),
                ("light", words.light),
                ("dark", words.dark),
            ],
            Change::Mode,
        ));
    if selected.family == "catppuccin" {
        body = body.child(editor.choices(
            (Item::Variant, Icon::Variant, words.variant, t.variant_hint),
            words,
            selected.variant,
            [
                ("frappe", words.frappe),
                ("macchiato", words.macchiato),
                ("mocha", words.mocha),
            ],
            Change::Variant,
        ));
    }
    if selected.family == "airy-glass" {
        if editor.panel.host.backdrop_supported.get() {
            let current = BackdropPreference::from_settings(&saved).as_str();
            body = body.child(editor.choices(
                (
                    Item::Backdrop,
                    Icon::Backdrop,
                    words.backdrop,
                    words.backdrop_hint,
                ),
                words,
                current,
                [
                    ("acrylic", words.backdrop_acrylic),
                    ("mica", words.backdrop_mica),
                    ("mica_alt", words.backdrop_mica_alt),
                    ("solid", words.backdrop_solid),
                ],
                Change::Backdrop,
            ));
        }
        let material = editor.panel.host.material;
        body = body.child(row(
            design,
            Icon::Backdrop,
            words.native_glass,
            words.fluent_hint,
            view()
                .accessible(true)
                .focusable(true)
                .role(AccessibilityRole::Status)
                .element_ref(&Item::Glass.target())
                .label(move || words.material(material.get()))
                .focus_visible(|s| {
                    s.outline(px(2.))
                        .outline_color(move || rgb(design.get().colors.focus()))
                })
                .child(
                    text(move || words.material(material.get()))
                        .test_id("window-material")
                        .role(AccessibilityRole::Status)
                        .accessibility_live_region(|| LiveRegion::Polite)
                        .text_color(move || {
                            let colors = design.get().colors;
                            rgb(if material.get() == Material::Failed {
                                colors.ink
                            } else {
                                colors.muted
                            })
                        }),
                ),
        ));
    } else {
        let labels = words.accents();
        body = body.child(editor.choices(
            (Item::Accent, Icon::Accent, words.accent, t.accent_hint),
            words,
            selected.accent,
            ACCENTS.into_iter().map(|c| c.0).zip(labels),
            Change::Accent,
        ));
    }
    body.child(editor.choices(
        (Item::Size, Icon::TextSize, words.size, t.size_hint),
        words,
        selected.size,
        [
            ("Small", words.small),
            ("Default", words.normal),
            ("Large", words.large),
            ("Extra Large", words.extra_large),
        ],
        Change::Size,
    ))
    .child(editor.choices(
        (Item::Density, Icon::Spacing, words.density, t.spacing_hint),
        words,
        selected.density,
        [
            ("Compact", words.compact),
            ("Default", words.standard),
            ("Comfortable", words.comfortable),
        ],
        Change::Density,
    ))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use prompthub_core::commands::{
        security::security_set_master_password,
        settings::{settings_get, settings_update},
    };
    use prompthub_core::error::ErrorCode;
    use prompthub_native::startup::open;
    use serde_json::json;
    use tempfile::tempdir;

    use super::{Change, Words};

    #[test]
    fn native_glass_labels_report_the_effective_material_in_every_language() {
        use crate::window::Material;

        for tag in prompthub_native::locale::LANGUAGES {
            let words = Words::for_tag(tag);
            assert!(words.native_glass.contains("Native Glass"));
            assert!(words.fluent_hint.contains("Fluent Blue"));
            assert!(words.material(Material::Acrylic).contains("Acrylic"));
            assert!(words.material(Material::Mica).contains("Mica"));
            assert!(words.material(Material::MicaAlt).contains("Mica Alt"));
            let mut labels = std::collections::HashSet::new();
            for material in [
                Material::Acrylic,
                Material::Mica,
                Material::MicaAlt,
                Material::Solid,
                Material::Inactive,
                Material::HighContrast,
                Material::TransparencyOff,
                Material::EffectsOff,
                Material::Unsupported,
                Material::Failed,
            ] {
                assert!(
                    labels.insert(words.material(material)),
                    "{tag}: {material:?}"
                );
            }
        }
    }

    #[test]
    fn language_picker_can_be_read_after_switching_to_an_unfamiliar_language() {
        for locale in prompthub_native::locale::LANGUAGES {
            let w = Words::for_tag(locale);
            assert_eq!(
                [w.en, w.zh, w.zh_tw, w.ja, w.fr, w.de, w.es],
                [
                    "English",
                    "简体中文",
                    "繁體中文",
                    "日本語",
                    "Français",
                    "Deutsch",
                    "Español"
                ],
            );
        }
    }

    #[test]
    fn missing_accessible_name_rejected_even_when_runtime_fallback_is_available() {
        let english = Words::for_tag("en");
        assert_eq!(Words::for_tag("unknown").search_label, english.search_label);
        for source in Words::SOURCES {
            let incomplete = source
                .lines()
                .filter(|line| !line.starts_with("search_label="));
            assert_eq!(Words::parse(incomplete).unwrap_err(), "search_label");
        }
    }

    #[test]
    fn appearance_round_trips_without_losing_inactive_colors_or_font_priority() {
        let root = tempdir().unwrap();
        let state = open(root.path()).unwrap();
        settings_update(&json!({"flavor": "Frappé", "density": "Compact"}), &state).unwrap();
        let light = Change::Mode("light").save(&state).unwrap();
        assert_eq!(light.theme_family.as_deref(), Some("catppuccin"));
        assert_eq!(light.theme, "light");
        let fonts = vec!["Unavailable Family".to_owned(), "Segoe UI".to_owned()];
        for change in [
            Change::Variant("macchiato"),
            Change::Accent("Sapphire"),
            Change::Family("airy-glass"),
            Change::Backdrop("mica"),
            Change::Backdrop("mica_alt"),
            Change::Backdrop("solid"),
            Change::Backdrop("acrylic"),
            Change::Backdrop("mica"),
            Change::Fonts(fonts.clone()),
            Change::Size("Extra Large"),
            Change::Density("Comfortable"),
        ] {
            change.save(&state).unwrap();
        }
        drop(state);
        let reopened = open(root.path()).unwrap();
        let saved = settings_get(&reopened).unwrap();
        assert_eq!(saved.theme_family.as_deref(), Some("airy-glass"));
        assert_eq!(saved.window_backdrop.as_deref(), Some("mica"));
        assert_eq!(saved.catppuccin_dark_variant.as_deref(), Some("macchiato"));
        assert_eq!(saved.accent_color.as_deref(), Some("Sapphire"));
        assert_eq!(saved.interface_font_stack, Some(fonts));
        assert_eq!(saved.density.as_deref(), Some("Comfortable"));
        assert_eq!(saved.font_scale.as_deref(), Some("Extra Large"));
        assert_eq!(saved.theme, "light");
        let restored = Change::Family("catppuccin").save(&reopened).unwrap();
        assert_eq!(restored.window_backdrop.as_deref(), Some("mica"));
        let appearance = super::Appearance::from_settings(&restored);
        assert_eq!(appearance.accent, "Sapphire");
        assert_eq!(appearance.variant, "macchiato");
        assert_eq!(appearance.mode, "light");
        assert_eq!(appearance.size, "Extra Large");
        assert_eq!(appearance.density, "Comfortable");
    }

    #[test]
    fn failed_save_can_retry_without_replacing_other_choices_or_masked_secrets() {
        let root = tempdir().unwrap();
        let state = open(root.path()).unwrap();
        security_set_master_password("synthetic-test-only".into(), &state).unwrap();
        let before = settings_update(
            &json!({
                "language": "es", "flavor": "Macchiato", "accentColor": "Peach",
                "githubToken": "synthetic-test-token",
                "sync": {"provider": "manual", "enabled": false, "password": "synthetic-test-secret"}
            }),
            &state,
        )
        .unwrap();
        let change = Change::Language("zh-TW");
        let handoff = state.begin_handoff(Duration::from_secs(1)).unwrap();
        assert_eq!(change.save(&state).unwrap_err().code, ErrorCode::Conflict);
        drop(handoff);
        assert_eq!(settings_get(&state).unwrap(), before);
        Change::Launch(true).save(&state).unwrap();
        Change::Minimized(true).save(&state).unwrap();
        Change::AutoSave(false).save(&state).unwrap();
        Change::Family("airy-glass").save(&state).unwrap();
        let saved = change.save(&state).unwrap();
        assert_eq!(saved.language, "zh-TW");
        assert_eq!(saved.launch_at_startup, Some(true));
        assert_eq!(saved.minimize_on_launch, Some(true));
        assert!(!saved.auto_save);
        assert_eq!(saved.theme_family.as_deref(), Some("airy-glass"));
        assert_eq!(saved.theme, "dark");
        assert_eq!(saved.accent_color.as_deref(), Some("Peach"));
        assert_eq!(saved.catppuccin_dark_variant.as_deref(), Some("macchiato"));
        assert_eq!(saved.has_github_token, Some(true));
        assert_eq!(saved.has_sync_password, Some(true));
        assert!(saved.github_token.is_none());
        assert!(saved.sync.as_ref().unwrap().password.is_none());
        drop(state);
        let reopened = open(root.path()).unwrap();
        assert_eq!(settings_get(&reopened).unwrap(), saved);
    }
}
