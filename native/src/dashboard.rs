use std::{cell::RefCell, rc::Rc};

use nsh_core::{LiveRegion, prelude::*};
use prompthub_core::{
    commands::dashboard::dashboard_stats,
    error::AppError,
    models::{DashboardStats, PromptRevisionSource, PromptType},
    services::dashboard::local_day_label,
};
use prompthub_native::{locale::LibraryText, publication::LibraryView};

use crate::{
    controls::{Panel, action, focus_ref, quiet},
    design::{Design, Palette},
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
    selected: Signal<Section>,
}

pub fn section(panel: Panel) -> AnyElement {
    let report = Rc::new(Report {
        panel,
        owner: Owner::current(),
        reads: RefCell::default(),
        page: signal_with(Page::Loading, SignalEquals::Never),
        selected: signal(Section::Leaders),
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
        let design = report.panel.design.get();
        let colors = design.colors;
        let body = view().flex_col().flex_none().min_w(px(0.)).gap_4();
        report.page.with(|page| match page {
            Page::Loading => body.child(
                text(words.loading)
                    .text_color(rgb(colors.muted))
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
                        action(library.retry, library.retry, colors, move || retry.load())
                            .test_id("dashboard-retry"),
                    ),
                )
            }
            Page::Ready(stats) => {
                let reload = report.clone();
                let refresh = quiet(words.reload, words.reload, colors, move || reload.load())
                    .test_id("dashboard-refresh");
                if stats.totals.prompts == 0 {
                    return body
                        .child(text(library.empty).accessibility_live_region(|| LiveRegion::Polite))
                        .child(view().flex_row().child(refresh));
                }
                body.child(summary(stats, words, design, refresh))
                    .child(tables(report.page, report.selected, words, colors))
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

fn summary(stats: &DashboardStats, w: &'static Words, design: Design, refresh: View) -> View {
    let colors = design.colors;
    let totals = &stats.totals;
    // Wrap in pairs so the fourth figure never sits alone at intermediate widths.
    let width = 144. * design.scale;
    let mut strip = view().flex_row().flex_wrap().gap_4();
    for pair in [
        [
            ("prompts", w.prompts, totals.prompts),
            ("favorites", w.favorites, totals.favorites),
        ],
        [
            ("versions", w.versions, totals.versions),
            ("uses", w.lifetime, totals.total_usage),
        ],
    ] {
        let mut group = view()
            .flex_row()
            .flex_wrap()
            .gap_4()
            .w(px(2. * width + 16.))
            .max_w_full()
            .flex_auto();
        for (key, label, value) in pair {
            group = group.child(
                readout(format!("{label}: {value}"), colors)
                    .test_id(&format!("dashboard-{key}"))
                    .flex_col()
                    .justify_between()
                    .gap_1()
                    .w(px(width))
                    .max_w_full()
                    .flex_auto()
                    .child(text(label).text_color(rgb(colors.muted)))
                    .child(
                        text(value.to_string())
                            .tabular_nums()
                            .text_size(px(32.))
                            .text_color(rgb(colors.output()))
                            .font_weight(FontWeight::NORMAL),
                    ),
            );
        }
        strip = strip.child(group);
    }
    let measured = stats.usage_trend.iter().map(|day| day.count).sum::<u64>();
    let notice = if measured == 0 {
        w.no_events.to_owned()
    } else {
        format!("{}: {measured}", w.measured)
    };
    view().flex_col().gap_3().child(strip).child(
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                text(notice)
                    .max_w_full()
                    .tabular_nums()
                    .accessibility_live_region(|| LiveRegion::Polite),
            )
            .child(refresh),
    )
}

fn tables(
    page: Signal<Page>,
    selected: Signal<Section>,
    w: &'static Words,
    colors: Palette,
) -> View {
    let mut tabs = view()
        .role(AccessibilityRole::Tablist)
        .flex_row()
        .flex_wrap()
        .gap_2();
    for (section, id, label) in [
        (Section::Leaders, "leaders", w.leaders),
        (Section::Trend, "trend", w.trend),
        (Section::Distribution, "distribution", w.breakdown),
        (Section::Edits, "edits", w.edits),
    ] {
        tabs = tabs.child(
            view()
                .element_ref(&focus_ref())
                .accessible(true)
                .focusable(true)
                .test_id(&format!("dashboard-{id}"))
                .role(AccessibilityRole::Tab)
                .label(label)
                .accessibility_state(move || AccessibilityState {
                    selected: selected.get() == section,
                    ..Default::default()
                })
                .on_press(move || selected.set(section))
                .max_w_full()
                .px_3()
                .py_2()
                .rounded(px(12.))
                .bg(move || {
                    rgb(if selected.get() == section {
                        colors.rail
                    } else {
                        colors.sheet
                    })
                })
                .border_b(px(2.))
                .border_color(move || {
                    rgb(if selected.get() == section {
                        colors.accent
                    } else {
                        colors.sheet
                    })
                })
                .hover(|s| s.bg(rgb(colors.well())))
                .active(|s| s.bg(rgb(colors.control())))
                .focus_visible(|s| {
                    s.outline(px(2.))
                        .outline_offset(px(2.))
                        .outline_color(rgb(colors.accent))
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
                table(stats, selected.get(), w, colors)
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

fn table(stats: &DashboardStats, section: Section, w: &Words, colors: Palette) -> View {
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
            let days = &stats.usage_trend[stats.usage_trend.len() - 7..];
            list = list.child(
                text(format!(
                    "{} · {} – {}",
                    w.past_week, days[0].day, days[6].day
                ))
                .text_color(rgb(colors.muted))
                .tabular_nums(),
            );
            for leader in &stats.usage_top {
                let daily = leader.recent_daily.map(|n| n.to_string()).join("   ");
                let detail = format!("{}   ·   {daily}", kind(leader.prompt_type, w));
                list = list.child(row(
                    &leader.title,
                    leader.usage_count.to_string(),
                    Some(detail),
                    colors,
                ));
            }
        }
        Section::Trend => {
            let peak = stats
                .usage_trend
                .iter()
                .map(|d| d.count)
                .max()
                .unwrap_or(0)
                .max(1);
            for day in stats.usage_trend.iter().rev() {
                list = list.child(
                    readout(format!("{} · {}: {}", day.day, w.trend, day.count), colors)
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
                                .bg(rgb(colors.control()))
                                .child(
                                    view()
                                        .h(px(8.))
                                        .rounded(px(4.))
                                        .w(relative(day.count as f32 / peak as f32))
                                        .bg(rgb(colors.output())),
                                ),
                        )
                        .child(
                            text(day.count.to_string())
                                .tabular_nums()
                                .text_color(rgb(colors.output())),
                        ),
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
                    colors,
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
                list = list.child(row(title, entry.count.to_string(), None, colors));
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
                list = list.child(row(title, entry.count.to_string(), None, colors));
            }
        }
        Section::Edits => {
            if stats.recent_edits.is_empty() {
                list = list.child(text(w.none));
            }
            for edit in &stats.recent_edits {
                let source = match edit.source_action {
                    PromptRevisionSource::Create => w.created,
                    PromptRevisionSource::Save => w.saved,
                    PromptRevisionSource::Manual => w.manual,
                    PromptRevisionSource::Rollback => w.rollback,
                    PromptRevisionSource::Import => w.imported,
                    PromptRevisionSource::Replace => w.replaced,
                };
                list = list.child(row(
                    &edit.title,
                    local_day_label(&edit.edited_at),
                    Some(source.to_owned()),
                    colors,
                ));
            }
        }
    }
    list
}

fn readout(label: String, colors: Palette) -> View {
    view()
        .accessible(true)
        .role(AccessibilityRole::Text)
        .label(label)
        .element_ref(&focus_ref())
        .focusable(true)
        .focus_visible(|s| {
            s.outline(px(2.))
                .outline_offset(px(2.))
                .outline_color(rgb(colors.accent))
        })
}

fn row(title: &str, value: String, detail: Option<String>, colors: Palette) -> View {
    let mut label = format!("{title}: {value}");
    let mut left = view()
        .flex_col()
        .gap_1()
        .min_w(px(0.))
        .flex_1()
        .child(text(title.to_owned()));
    if let Some(detail) = detail {
        label.push_str(" · ");
        label.push_str(&detail);
        left = left.child(text(detail).tabular_nums().text_color(rgb(colors.muted)));
    }
    readout(label, colors)
        .flex_row()
        .gap_4()
        .py_2()
        .items_center()
        .child(left)
        .child(
            text(value)
                .tabular_nums()
                .text_right()
                .text_color(rgb(colors.output()))
                .font_weight(FontWeight::SEMIBOLD),
        )
}
