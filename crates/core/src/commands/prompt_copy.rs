//! Desktop copy spans a secure read, an external clipboard commit and an
//! independent usage transaction. Never keep a connection while waiting for input.
use std::collections::HashMap;

use crate::{
    error::AppError,
    models::Variable,
    services::{
        prompt::{self, PromptCopy, PromptCreate, PromptUsage},
        reference,
    },
    state::{AccessPhase, AppState, AuthorizationSnapshot},
};

use super::{conn, read_conn, CommandConnection};

pub enum Source {
    Saved(String),
    Draft(Box<PromptCreate>),
}

pub struct Session {
    connection: CommandConnection,
    admitted: AuthorizationSnapshot,
    id: Option<String>,
}

pub struct Definition {
    pub variables: Vec<Variable>,
    pub parts: PromptCopy,
}

impl Definition {
    /// Substitute once, including placeholders introduced by reference expansion.
    pub fn render(mut self, values: &HashMap<String, String>) -> PromptCopy {
        if !values.is_empty() {
            let fields = self
                .parts
                .system_prompt
                .iter_mut()
                .chain(std::iter::once(&mut self.parts.user_prompt))
                .chain(
                    self.parts
                        .messages
                        .iter_mut()
                        .map(|message| &mut message.content),
                );
            for field in fields.filter(|field| field.contains("{{")) {
                *field = prompt::substitute_placeholders(field, values);
            }
        }
        self.parts
    }
}

pub fn prepare(
    state: &AppState,
    admitted: AuthorizationSnapshot,
    source: &Source,
) -> Result<(Session, Definition), AppError> {
    // The edited draft can already be private even if its saved source is
    // public. Reject it before projecting either variable labels or content.
    if !admitted.is_unlocked()
        && matches!(source, Source::Draft(draft) if draft.is_private == Some(true))
    {
        return Err(AppError::unauthorized("unlock the library before copying"));
    }
    let writable =
        matches!(source, Source::Saved(_)) && state.access_phase() != AccessPhase::PendingRestart;
    let connection = if writable {
        conn(state)?
    } else {
        read_conn(state)?
    };
    let (id, definition) = match source {
        Source::Saved(id) => {
            // Variables, bodies and every reference edge must agree, including
            // when a helper saves a new version in the middle of expansion.
            let tx = connection
                .unchecked_transaction()
                .map_err(|_| AppError::internal("could not start copy snapshot"))?;
            let original = prompt::get_secure(&tx, &state.encryption, id)?;
            if original.is_locked {
                return Err(AppError::unauthorized("unlock the library before copying"));
            }
            let (expanded, unexpanded) = reference::expand_copy(&tx, &state.encryption, &original)?;
            tx.commit()
                .map_err(|_| AppError::internal("could not finish copy snapshot"))?;
            (
                Some(id.clone()),
                Definition {
                    variables: expanded.variables,
                    parts: PromptCopy {
                        system_prompt: expanded.system_prompt,
                        user_prompt: expanded.user_prompt,
                        messages: expanded.messages,
                        unexpanded,
                    },
                },
            )
        }
        // Unsaved content has no stored edges or usage history.
        Source::Draft(draft) => (
            None,
            Definition {
                variables: draft.variables.clone().unwrap_or_default(),
                parts: PromptCopy {
                    system_prompt: draft.system_prompt.clone(),
                    user_prompt: draft.user_prompt.clone(),
                    messages: draft.messages.clone().unwrap_or_default(),
                    unexpanded: Vec::new(),
                },
            },
        ),
    };
    state.with_admitted_key(admitted, |_| {
        Ok((
            Session {
                connection,
                admitted,
                id,
            },
            definition,
        ))
    })
}

impl Session {
    pub fn authorization(&self) -> AuthorizationSnapshot {
        self.admitted
    }
    /// `transfer` is the final ownership transfer of a prepared payload only.
    /// Never wait for access, allocate the payload or re-enter core under the
    /// key mutex. A successful transfer cannot be undone by a bookkeeping error.
    pub fn commit(
        self,
        state: &AppState,
        transfer: impl FnOnce() -> Result<(), AppError>,
    ) -> Result<Option<Result<PromptUsage, AppError>>, AppError> {
        state.with_admitted_key(self.admitted, |_| transfer())?;
        Ok(self.id.map(|id| {
            if self.connection._lease.read_only {
                Err(AppError::conflict("restart before recording usage"))
            } else {
                prompt::increment_usage(&self.connection, &id)
            }
        }))
    }
}
