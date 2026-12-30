use std::{cell::RefCell, fmt::Write, rc::Rc};

use nsh_core::{
    LiveRegion,
    element::after_render,
    keymap::{Key, Keystroke},
    prelude::*,
};
use prompthub_core::{
    commands::dashboard::dashboard_stats,
    error::AppError,
    models::{DashboardStats, PromptRevisionSource, PromptType, RECENT_DAILY_DAYS},
    services::dashboard::local_day_label,
};
use prompthub_native::{locale::LibraryText, publication::LibraryView};

use crate::{
    controls::{Panel, action, choice_feedback, focus_ref, quiet},
    design::Design,
};

crate::catalog!(
    Words,
    "dashboard",
    loading,
    failure,
    reload,
    prompts,
    favorites,
    versions,
    lifetime,
    leaders,
    trend,
    breakdown,
    edits,
    past_week,
    measured,
    no_events,
    coverage,
    types,
    folders,
    tags,
    remainder,
    none,
    kind_text,
    image,
    video,
    created,
    saved,
    manual,
    rollback,
    imported,
    replaced
);

#[derive(Clone, Copy, PartialEq)]
enum Section {
    Leaders,
    Trend,
    Distribution,
    Edits,
}

#[derive(Clone, Copy)]
pub(crate) struct Tabs {
    selected: Signal<Section>,
    focused: Stored<Option<Section>>,
    restore: Stored<Option<Section>>,
}

impl Tabs {
    pub(crate) fn new() -> Self {
        Self {
            selected: signal(Section::Leaders),
            focused: stored(None),
            restore: stored(None),
        }
    }

    pub(crate) fn remember(self) {
        self.restore.replace(self.focused.replace(None));
    }

    pub(crate) fn returning(self) -> bool {
        self.restore.get().is_some()
    }

    pub(crate) fn cancel(self) {
        self.restore.replace(None);
    }
}

enum Page {
    Loading,
    Failed(AppError),
    Ready(Box<DashboardStats>),
}

struct Report {
    panel: Panel,
    owner: Owner,
    reads: RefCell<LibraryView>,
    page: Signal<Page>,
    tabs: Tabs,
}

pub fn section(panel: Panel, tabs: Tabs) -> AnyElement {
    let report = Rc::new(Report {
        panel,
        owner: Owner::current(),
        reads: RefCell::default(),
        page: signal_with(Page::Loading, SignalEquals::Never),
        tabs,
    });
    let watcher = report.clone();
    spawn(async move {
        let mut changes = match watcher.panel.state.subscribe_authorization() {
            Ok(changes) => changes,
            Err(error) => return watcher.page.set(Page::Failed(error)),
        };
        watcher.load();
        while changes.changed().await.is_ok() {
            watcher.load();
        }
    });
    dynamic(move || {
        let tag = report.panel.language.get();
        let words = Words::for_tag(tag);
        let library = LibraryText::for_tag(tag);
        // Bind paint and reflow in place so zoom cannot detach the focused control.
        let design = report.panel.design;
        let body = view().flex_col().flex_none().min_w(px(0.)).gap_4();
        report.page.with(|page| match page {
            Page::Loading => body.child(
                text(words.loading)
                    .text_color(move || rgb(design.get().colors.muted))
                    .accessibility_live_region(|| LiveRegion::Polite),
            ),
            Page::Failed(error) => {
                let retry = report.clone();
                body.child(
                    text(format!("{} · {}", words.failure, error.code_str()))
                        .accessibility_live_region(|| LiveRegion::Assertive),
                )
                .child(
                    view().flex_row().child(
                        action(library.retry, library.retry, design, move || retry.load())
                            .test_id("dashboard-retry"),
                    ),
                )
            }
            Page::Ready(stats) => {
                let reload = report.clone();
                let refresh = quiet(words.reload, words.reload, design, move || reload.load())
                    .test_id("dashboard-refresh");
                if stats.totals.prompts == 0 {
                    return body
                        .child(text(library.empty).accessibility_live_region(|| LiveRegion::Polite))
                        .child(view().flex_row().child(refresh));
                }
                body.child(summary(stats, words, design, refresh))
                    .child(tables(report.page, report.tabs, words, design))
            }
        })
    })
    .into_element()
}

impl Report {
    fn load(self: &Rc<Self>) {
        let state = self.panel.state.clone();
        let (request, _) = match self.reads.borrow_mut().request(&state) {
            Ok(read) => read,
            Err(error) => return self.page.set(Page::Failed(error)),
        };
        let page = self.page;
        page.set(Page::Loading);
        self.owner.run(|| {
            spawn(async move {
                let worker = state.clone();
                let next = match blocking(move || dashboard_stats(&worker)).await {
                    Ok(Ok(stats)) => Page::Ready(Box::new(stats)),
                    Ok(Err(error)) => Page::Failed(error),
                    Err(_) => Page::Failed(AppError::internal("Activity worker stopped")),
                };
                batch(|| {
                    if let Err(error) = request.publish(&state, || page.set(next)) {
                        page.set(Page::Failed(error));
                    }
                });
            })
        });
    }
}

fn summary(stats: &DashboardStats, w: &'static Words, design: Memo<Design>, refresh: View) -> View {
    let totals = &stats.totals;
    // Both date labels come from the same local-day snapshot as the counts.
    let days = &stats.usage_trend;
    let range = format!("{} – {}", days[0].day, days[days.len() - 1].day);
    let measured = days.iter().map(|day| day.count).sum::<u64>();
    let (label, reading) = if measured == 0 {
        (w.no_events, format!("{} · {range}", w.no_events))
    } else {
        (w.measured, format!("{}: {measured} · {range}", w.measured))
    };
    let mut period = readout(reading, design)
        .test_id("dashboard-period")
        .accessibility_live_region(|| LiveRegion::Polite)
        .flex_row()
        .flex_wrap()
        .items_center()
        .max_w_full()
        .gap_3();
    if measured != 0 {
        period = period.child(
            text(measured.to_string())
                .tabular_nums()
                .text_size(px(36.))
                .font_weight(FontWeight::NORMAL),
        );
    }
    period = period.child(
        view()
            .flex_col()
            .max_w_full()
            .gap_1()
            .child(text(label).font_weight(FontWeight::SEMIBOLD))
            .child(
                text(range)
                    .tabular_nums()
                    .text_color(move || rgb(design.get().colors.muted)),
            ),
    );
    let mut strip = view()
        .flex_row()
        .flex_wrap()
        .gap_4()
        .border_t_1()
        .border_color(move || rgb(design.get().colors.line))
        .pt_3();
    for (id, label, value) in [
        ("dashboard-prompts", w.prompts, totals.prompts),
        ("dashboard-favorites", w.favorites, totals.favorites),
        ("dashboard-versions", w.versions, totals.versions),
        ("dashboard-uses", w.lifetime, totals.total_usage),
    ] {
        let number = value.to_string();
        // Reflow whole measures before splitting long localized labels or large totals.
        let width = (number.len() as f32 * 14.).max(144.);
        strip = strip.child(
            readout(format!("{label}: {number}"), design)
                .test_id(id)
                .flex_col()
                .justify_between()
                .gap_1()
                .w(move || px(width * design.get().scale))
                .max_w_full()
                .flex_auto()
                .child(text(label).text_color(move || rgb(design.get().colors.muted)))
                .child(text(number).tabular_nums().text_size(px(20.))),
        );
    }
    view()
        .flex_col()
        .gap_3()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_3()
                .child(period)
                .child(refresh),
        )
        .child(strip)
}

fn tables(page: Signal<Page>, visit: Tabs, w: &'static Words, design: Memo<Design>) -> View {
    let selected = visit.selected;
    let mut tabs = view()
        .role(AccessibilityRole::Tablist)
        .flex_row()
        .flex_wrap()
        .gap_2();
    let choices = [
        (Section::Leaders, "dashboard-leaders", w.leaders),
        (Section::Trend, "dashboard-trend", w.trend),
        (Section::Distribution, "dashboard-distribution", w.breakdown),
        (Section::Edits, "dashboard-edits", w.edits),
    ];
    let targets = choices.map(|(section, _, _)| (section, focus_ref()));
    let select = move |index: usize| {
        let (section, target) = targets[index];
        selected.set(section);
        after_render(move || target.focus());
    };
    for (index, (section, id, label)) in choices.into_iter().enumerate() {
        let target = targets[index].1;
        target.on_focus_in(move || {
            visit.focused.replace(Some(section));
        });
        target.on_focus_out(move || {
            if visit.focused.get() == Some(section) {
                visit.focused.replace(None);
            }
        });
        if visit.restore.get() == Some(section) {
            after_render(move || {
                if visit.restore.replace(None) == Some(section) {
                    target.focus();
                }
            });
        }
        let keys = [Key::Left, Key::Right, Key::Home, Key::End];
        tabs = tabs.child(
            view()
                .element_ref(&targets[index].1)
                .accessible(true)
                .focusable(true)
                .test_id(id)
                .role(AccessibilityRole::Tab)
                .label(label)
                .accessibility_state(move || AccessibilityState {
                    selected: selected.get() == section,
                    ..Default::default()
                })
                .on_press(move || select(index))
                .capture_keys(KeyCapture::keys(keys.into_iter().map(|key| Keystroke {
                    key,
                    modifiers: Default::default(),
                })))
                .on_key_down(move |event: &KeyEvent| {
                    if event.default_prevented && !event.is_composing {
                        let last = targets.len() - 1;
                        match event.key.as_str() {
                            "ArrowLeft" => select(index.saturating_sub(1)),
                            "ArrowRight" => select((index + 1).min(last)),
                            "Home" => select(0),
                            "End" => select(last),
                            _ => {}
                        }
                    }
                })
                .max_w_full()
                .px_3()
                .py_2()
                .rounded(px(4.))
                .bg(move || {
                    let colors = design.get().colors;
                    rgb(if selected.get() == section {
                        colors.rail
                    } else {
                        colors.sheet
                    })
                })
                .map(|tab| choice_feedback(tab, design))
                .border_b(px(2.))
                .border_color(move || {
                    let colors = design.get().colors;
                    if selected.get() == section {
                        rgb(colors.focus()).into()
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .hover(|s| {
                    s.border_color(move || {
                        let colors = design.get().colors;
                        if selected.get() == section {
                            rgb(colors.focus()).into()
                        } else if colors.high_contrast() {
                            rgb(colors.edge()).into()
                        } else {
                            AdaptiveColor::TRANSPARENT
                        }
                    })
                })
                .child(text(label).max_w_full().font_weight(FontWeight::SEMIBOLD)),
        );
    }
    view()
        .flex_col()
        .gap_4()
        .child(tabs)
        .child(dynamic(move || {
            page.with(|page| {
                let Page::Ready(stats) = page else {
                    return view();
                };
                table(stats, selected.get(), w, design)
            })
        }))
}

fn kind(value: PromptType, w: &Words) -> &'static str {
    match value {
        PromptType::Text => w.kind_text,
        PromptType::Image => w.image,
        PromptType::Video => w.video,
    }
}

fn table(stats: &DashboardStats, section: Section, w: &Words, design: Memo<Design>) -> View {
    let muted = move || rgb(design.get().colors.muted);
    let mut list = view().flex_col().gap_2();
    let heading = |name: &'static str| {
        text(name)
            .role(AccessibilityRole::Header)
            .text_size(px(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .mt_3()
    };
    match section {
        Section::Leaders => {
            let days = &stats.usage_trend[stats.usage_trend.len() - RECENT_DAILY_DAYS..];
            list = list.child(
                text(format!(
                    "{} · {} – {}",
                    w.past_week,
                    days[0].day,
                    days[RECENT_DAILY_DAYS - 1].day
                ))
                .text_color(muted)
                .tabular_nums(),
            );
            for (index, leader) in stats.usage_top.iter().enumerate() {
                let kind = kind(leader.prompt_type, w);
                let lifetime = format!("{}: {}", w.lifetime, leader.usage_count);
                let mut label = format!("{} · {kind} · {lifetime} · {}", leader.title, w.past_week);
                let mut daily = format!("{kind} ·");
                for (day, count) in days.iter().zip(leader.recent_daily) {
                    write!(label, " · {}: {count}", day.day).unwrap();
                    write!(daily, "   {count}").unwrap();
                }
                list = list.child(
                    readout(label, design)
                        .test_id(&format!("dashboard-leader-{index}"))
                        .flex_col()
                        .gap_1()
                        .py_2()
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .justify_between()
                                .gap_2()
                                .child(
                                    text(leader.title.clone())
                                        .max_w_full()
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(text(lifetime).max_w_full().tabular_nums()),
                        )
                        .child(
                            text(daily)
                                .tabular_nums()
                                .text_color(move || rgb(design.get().colors.output())),
                        ),
                );
            }
        }
        Section::Trend => {
            list = list.child(text(w.coverage).text_color(muted));
            let peak = stats.usage_trend.iter().map(|d| d.count).max().unwrap_or(0);
            if peak == 0 {
                return list;
            }
            for day in stats.usage_trend.iter().rev() {
                list = list.child(
                    readout(format!("{} · {}: {}", day.day, w.trend, day.count), design)
                        .test_id(&format!("dashboard-day-{}", day.day))
                        .flex_row()
                        .gap_4()
                        .py_1()
                        .items_center()
                        .child(text(day.day.clone()).tabular_nums())
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.))
                                .rounded(px(4.))
                                .bg(move || rgb(design.get().colors.control()))
                                .child(
                                    view()
                                        .h(px(8.))
                                        .rounded(px(4.))
                                        .w(relative(day.count as f32 / peak as f32))
                                        .bg(move || rgb(design.get().colors.accent)),
                                ),
                        )
                        .child(text(day.count.to_string()).tabular_nums()),
                );
            }
        }
        Section::Distribution => {
            list = list.child(heading(w.types));
            for entry in &stats.type_distribution {
                list = list.child(row(
                    kind(entry.prompt_type, w),
                    entry.count.to_string(),
                    None,
                    design,
                ));
            }
            list = list.child(heading(w.folders));
            if stats.folder_distribution.is_empty() {
                list = list.child(text(w.none));
            }
            for entry in &stats.folder_distribution {
                let title = if entry.folder_id.is_none() {
                    w.remainder
                } else {
                    &entry.name
                };
                list = list.child(row(title, entry.count.to_string(), None, design));
            }
            list = list.child(heading(w.tags));
            if stats.tag_distribution.is_empty() {
                list = list.child(text(w.none));
            }
            for entry in &stats.tag_distribution {
                let title = if entry.aggregated {
                    w.remainder
                } else {
                    &entry.tag
                };
                list = list.child(row(title, entry.count.to_string(), None, design));
            }
        }
        Section::Edits => {
            if stats.recent_edits.is_empty() {
                list = list.child(text(w.none));
            }
            for (index, edit) in stats.recent_edits.iter().enumerate() {
                let source = match edit.source_action {
                    PromptRevisionSource::Create => w.created,
                    PromptRevisionSource::Save => w.saved,
                    PromptRevisionSource::Manual => w.manual,
                    PromptRevisionSource::Rollback => w.rollback,
                    PromptRevisionSource::Import => w.imported,
                    PromptRevisionSource::Replace => w.replaced,
                };
                list = list.child(
                    row(
                        &edit.title,
                        local_day_label(&edit.edited_at),
                        Some(source),
                        design,
                    )
                    .test_id(&format!("dashboard-edit-{index}")),
                );
            }
        }
    }
    list
}

fn readout(label: String, design: Memo<Design>) -> View {
    view()
        .accessible(true)
        .role(AccessibilityRole::Text)
        .label(label)
        .element_ref(&focus_ref())
        .focusable(true)
        .focus_visible(|s| {
            s.outline(px(2.))
                .outline_offset(px(2.))
                .outline_color(move || rgb(design.get().colors.focus()))
        })
}

fn row(title: &str, value: String, detail: Option<&'static str>, design: Memo<Design>) -> View {
    let mut label = format!("{title}: {value}");
    let mut left = view()
        .flex_col()
        .gap_2()
        .min_w(px(0.))
        .flex_1()
        .child(text(title.to_owned()));
    if let Some(detail) = detail {
        label.push_str(" · ");
        label.push_str(detail);
        left = left.child(text(detail).text_color(move || rgb(design.get().colors.muted)));
    }
    readout(label, design)
        .flex_row()
        .gap_4()
        .py_2()
        .items_center()
        .child(left)
        .child(
            text(value)
                .tabular_nums()
                .text_right()
                .font_weight(FontWeight::SEMIBOLD),
        )
}
