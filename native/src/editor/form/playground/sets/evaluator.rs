use super::*;
use prompthub_core::models::EvaluatorInput;
use serde_json::json;

#[derive(Clone, Copy)]
pub(super) struct Draft {
    name: Signal<String>,
    kind: Signal<&'static str>,
    use_expected: Signal<bool>,
    value: Signal<String>,
    pattern: Signal<String>,
    operator: Signal<&'static str>,
    threshold: Signal<String>,
    open: Signal<bool>,
}

impl Draft {
    pub(super) fn new() -> Self {
        Self {
            name: signal(String::new()),
            kind: signal("manual"),
            use_expected: signal(true),
            value: signal(String::new()),
            pattern: signal(String::new()),
            operator: signal("gte"),
            threshold: signal(String::new()),
            open: signal(false),
        }
    }
}

impl Sets {
    pub(super) fn evaluator(self) -> View {
        let f = self.play.form;
        let w = self.w;
        let Draft {
            name,
            kind,
            use_expected,
            value,
            pattern,
            operator,
            threshold,
            open,
        } = self.evaluator.with(|draft| *draft);
        let toggle = f
            .chip_toggle(
                "sets-evaluator",
                w.evaluator,
                move || open.get(),
                move || {
                    self.play.notice.set(String::new());
                    open.update(|shown| *shown = !*shown);
                },
            )
            .disabled(self.play.busy);
        let form = move || {
            let mut kinds = f.segmented_track().test_id("sets-kind-segmented");
            for (key, caption) in [
                ("manual", w.manual),
                ("exact", w.exact),
                ("contains", w.contains),
                ("regex", w.regex),
                ("numeric", w.numeric),
            ] {
                kinds = kinds.child(
                    f.segment(
                        &format!("sets-kind-{key}"),
                        caption,
                        move || kind.get() == key,
                        move || kind.set(key),
                    )
                    .disabled(self.play.busy),
                );
            }
            let settings = dynamic(move || match kind.get() {
                "exact" | "contains" => column()
                    .child(row().child(f.chip_toggle(
                        "sets-use-expected",
                        w.use_expected,
                        move || use_expected.get(),
                        move || use_expected.update(|use_case| *use_case = !*use_case),
                    )))
                    .child(dynamic(move || {
                        (!use_expected.get()).then(|| f.field("sets-value", w.value, value, 72.))
                    })),
                "regex" => f.field("sets-pattern", w.pattern, pattern, 72.),
                "numeric" => {
                    let mut operations = f.segmented_track().test_id("sets-operator-segmented");
                    for (key, sign) in [
                        ("gt", ">"),
                        ("gte", "≥"),
                        ("eq", "="),
                        ("lte", "≤"),
                        ("lt", "<"),
                    ] {
                        operations = operations.child(f.segment(
                            &format!("sets-operator-{key}"),
                            sign,
                            move || operator.get() == key,
                            move || operator.set(key),
                        ));
                    }
                    column()
                        .child(row().child(f.section_heading(w.operator)).child(operations))
                        .child(f.field("sets-threshold", w.threshold, threshold, 0.))
                }
                _ => column(),
            });
            let create = f
                .primary_button("sets-create", w.create, move || {
                    let name = name.get_untracked();
                    if name.trim().is_empty() {
                        return self
                            .play
                            .notice
                            .set(format!("{}: {}", w.eval_name, w.required));
                    }
                    let kind = kind.get_untracked();
                    let config = match kind {
                        "exact" | "contains" if !use_expected.get_untracked() => {
                            value.with_untracked(|s| json!({"value": s}))
                        }
                        "regex" => pattern.with_untracked(|s| json!({"pattern": s})),
                        "numeric" => {
                            let threshold = threshold.with_untracked(|s| {
                                s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
                            });
                            let Some(threshold) = threshold else {
                                return self.play.notice.set(w.bad_number.into());
                            };
                            json!({"operator": operator.get_untracked(), "threshold": threshold})
                        }
                        _ => json!({}),
                    };
                    let input = EvaluatorInput {
                        name,
                        kind: kind.into(),
                        config,
                    };
                    // Core validates patterns with the same engine used to grade each output.
                    self.submit(
                        if kind == "regex" {
                            w.bad_regex
                        } else {
                            w.bad_evaluator
                        },
                        move |state| api::evaluator_create(input, state),
                        move |_| self.play.notice.set(f.w.saved.into()),
                    );
                })
                .disabled(self.play.busy);
            column()
                .child(f.field("sets-eval-name", w.eval_name, name, 0.))
                .child(row().child(kinds))
                .child(settings)
                .child(row().child(create))
        };
        column()
            .child(row().child(toggle))
            .child(dynamic(move || open.get().then(form)))
    }
}
