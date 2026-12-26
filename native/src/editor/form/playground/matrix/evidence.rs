use super::*;
use prompthub_core::models::EvaluationResult;
use std::borrow::Cow;

impl Matrix {
    fn terms(self) -> &'static sets::CopyText {
        self.play
            .editor
            .with(|editor| sets::CopyText::for_tag(editor.panel.language.get()))
    }

    pub(super) fn kind(self, kind: &str) -> &str {
        let terms = self.terms();
        match kind {
            "manual" => terms.manual,
            "exact" => terms.exact,
            "contains" => terms.contains,
            "regex" => terms.regex,
            "numeric" => terms.numeric,
            other => other,
        }
    }

    pub(super) fn evidence_text(self, result: &EvaluationResult) -> Cow<'_, str> {
        localized(self.words, self.terms(), &result.kind, &result.evidence)
    }
}

// v8 stores rendered evidence, including free-form legacy notes. Translate only
// the evaluator's own templates; never rewrite recorded values or custom notes.
fn localized<'a>(
    w: &'static MatrixText,
    terms: &'static sets::CopyText,
    kind: &str,
    value: &'a str,
) -> Cow<'a, str> {
    let template = match (kind, value) {
        ("manual", "Awaiting manual review") => return Cow::Borrowed(w.awaiting),
        ("manual", "Manual review") => return Cow::Borrowed(terms.manual),
        ("exact", "No expected output configured") => return Cow::Borrowed(w.no_expected),
        ("contains", "No contains value configured") => return Cow::Borrowed(w.no_needle),
        ("exact", _) => ("Expected exact output ", w.exact_output),
        ("contains", _) => ("Expected output to contain ", w.must_contain),
        ("regex", _) => ("Pattern ", terms.pattern),
        ("numeric", "numeric evaluator output must be a finite number") => {
            return Cow::Borrowed(w.non_finite);
        }
        ("numeric", _) => {
            if let Some((observed, threshold)) = value
                .strip_prefix("Observed ")
                .and_then(|s| s.split_once("; required "))
            {
                return Cow::Owned(format!(
                    "{} {observed}; {} {threshold}",
                    w.observed, w.required
                ));
            }
            return Cow::Borrowed(value);
        }
        _ => return Cow::Borrowed(value),
    };
    if let Some(payload) = value.strip_prefix(template.0)
        && payload.starts_with('`')
        && payload.ends_with('`')
    {
        return Cow::Owned(format!("{} {payload}", template.1));
    }
    Cow::Borrowed(value)
}

#[test]
fn labels_translate_without_interpreting_recorded_text() {
    let zh = |kind, value| {
        localized(
            MatrixText::for_tag("zh"),
            sets::CopyText::for_tag("zh"),
            kind,
            value,
        )
    };
    assert_eq!(zh("manual", "Awaiting manual review"), "等待人工评审");
    assert_eq!(
        zh("numeric", "Observed 4; required >= 5"),
        "实际值 4; 要求 >= 5"
    );
    assert_eq!(
        zh(
            "contains",
            "Expected output to contain `Awaiting manual review`"
        ),
        "预期输出包含 `Awaiting manual review`"
    );
    assert_eq!(zh("manual", "Pattern `draft`"), "Pattern `draft`");
    assert_eq!(
        zh(
            "numeric",
            "numeric evaluator output must be a finite number"
        ),
        "输出必须是有限数值"
    );
}
