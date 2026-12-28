use std::{collections::HashMap, rc::Rc};

use nsh_core::prelude::*;

use super::work::{Receipt, Usage};

prompthub_native::catalog!(
    Words,
    "copy",
    copy,
    copied,
    failed,
    waiting,
    locked,
    success,
    error,
    denied,
    usage_failed,
    unexpanded,
    cycle,
    missing,
    ambiguous,
    locked_ref,
    depth,
    fill,
    required,
    cancel,
    confirm,
);

pub enum Outcome {
    Copied(Receipt),
    Failed,
    Denied,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum CopyStatus {
    Copied,
    Failed,
}

impl CopyStatus {
    pub fn caption(self, words: &Words) -> &'static str {
        match self {
            Self::Copied => words.copied,
            Self::Failed => words.failed,
        }
    }
}

struct Notice {
    id: SharedString,
    outcome: Outcome,
}

/// A copy owns only this notice slot. Save feedback belongs to the editor.
#[derive(Clone, Copy)]
pub struct Feedback {
    notice: Signal<Option<Rc<Notice>>>,
    counts: Signal<HashMap<String, i64>>,
}

impl Default for Feedback {
    fn default() -> Self {
        Self {
            notice: signal_with(None, SignalEquals::Never),
            counts: signal_with(HashMap::new(), SignalEquals::Never),
        }
    }
}

impl Feedback {
    pub fn clear(self) {
        self.notice.set(None);
    }

    pub fn revoke(self) {
        self.clear();
        self.counts.update(HashMap::clear);
    }

    pub fn count(self, id: &str, initial: i64) -> i64 {
        self.counts
            .with(|counts| counts.get(id).copied().unwrap_or(initial).max(initial))
    }

    pub fn caption(self, id: &str, words: &Words) -> &'static str {
        self.status(id)
            .map_or(words.copy, |status| status.caption(words))
    }

    pub(crate) fn status(self, id: &str) -> Option<CopyStatus> {
        self.notice.with(|notice| {
            let notice = notice
                .as_deref()
                .filter(|notice| notice.id.as_str() == id)?;
            Some(match notice.outcome {
                Outcome::Copied(_) => CopyStatus::Copied,
                Outcome::Denied | Outcome::Failed => CopyStatus::Failed,
            })
        })
    }

    /// The returned dismissal applies only to this activation, even if a
    /// second copy of the same prompt finishes before the timer expires.
    pub fn replace(self, id: SharedString, outcome: Outcome) -> impl FnOnce() + 'static {
        if let Outcome::Copied(Receipt {
            usage: Usage::Recorded(count),
            ..
        }) = &outcome
        {
            self.counts.update(|counts| {
                counts.insert(id.to_string(), *count);
            });
        }
        let next = Rc::new(Notice { id, outcome });
        let token = Rc::downgrade(&next);
        self.notice.set(Some(next));
        move || {
            if let Some(issued) = token.upgrade()
                && self.notice.with_untracked(|current| {
                    current.as_ref().is_some_and(|now| Rc::ptr_eq(now, &issued))
                })
            {
                self.clear();
            }
        }
    }

    pub fn message_for(self, id: &str, words: &Words) -> Option<String> {
        let notice = self.notice.get()?;
        if notice.id.as_str() != id {
            return None;
        }
        Some(notice.message(words))
    }

    pub fn message(self, words: &Words) -> Option<String> {
        Some(self.notice.get()?.message(words))
    }
}

impl Notice {
    fn message(&self, words: &Words) -> String {
        let receipt = match &self.outcome {
            Outcome::Copied(receipt) => receipt,
            Outcome::Failed => return words.error.into(),
            Outcome::Denied => return words.denied.into(),
        };
        let mut message = words.success.to_owned();
        if receipt.usage == Usage::Failed {
            message.push(' ');
            message.push_str(words.usage_failed);
        }
        if !receipt.warnings.is_empty() {
            message.push(' ');
            message.push_str(words.unexpanded);
            for (index, reason) in receipt.warnings.iter().enumerate() {
                message.push_str(if index == 0 { ": " } else { ", " });
                message.push_str(match reason.as_str() {
                    "locked" => words.locked_ref,
                    "ambiguous" => words.ambiguous,
                    "cycle" => words.cycle,
                    "depth" => words.depth,
                    _ => words.missing,
                });
            }
        }
        message
    }
}
