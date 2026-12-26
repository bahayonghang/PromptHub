use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use prompthub_core::{
    commands::prompt_copy::{self, Definition, Session, Source},
    error::AppError,
    models::Variable,
    services::prompt::PromptCopy,
    state::{AppState, AuthorizationSnapshot},
};

pub type Values = HashMap<String, String>;

pub struct Request {
    pub authorization: AuthorizationSnapshot,
    source: Source,
    active: Arc<AtomicBool>,
}

pub struct Preview {
    pub variables: Vec<Variable>,
    pub text: String,
}

pub enum Step {
    Fill(Vec<Variable>, Values),
    Ready(Box<Payload>),
}

pub struct Payload {
    session: Session,
    parts: PromptCopy,
    active: Arc<AtomicBool>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Usage {
    Draft,
    Recorded(i64),
    Failed,
}

pub struct Receipt {
    pub usage: Usage,
    pub warnings: Vec<String>,
}

impl Payload {
    #[cfg(any(windows, test))]
    pub fn write<T>(
        self,
        state: &AppState,
        stage: impl FnOnce(&str) -> Result<T, AppError>,
        transfer: impl FnOnce(T) -> Result<(), AppError>,
    ) -> Result<Receipt, AppError> {
        self.write_owned(state, |text| stage(&text), transfer)
    }

    // Unix keeps the UTF-8 buffer until admission; Windows stages UTF-16 instead.
    pub(super) fn write_owned<T>(
        self,
        state: &AppState,
        stage: impl FnOnce(String) -> Result<T, AppError>,
        transfer: impl FnOnce(T) -> Result<(), AppError>,
    ) -> Result<Receipt, AppError> {
        if !self.active.load(Ordering::Acquire)
            || state.authorization_snapshot()? != self.session.authorization()
        {
            return Err(AppError::unauthorized("copy no longer active"));
        }
        // No token titles or prompt content belong in a receipt.
        let mut warnings = Vec::new();
        for warning in self.parts.unexpanded {
            if !warnings.contains(&warning.reason) {
                warnings.push(warning.reason);
            }
        }
        let text = format_text(
            self.parts.system_prompt,
            self.parts.user_prompt,
            self.parts.messages,
        )?;
        if text.contains('\0') {
            return Err(AppError::validation(
                "clipboard text contains a null character",
            ));
        }
        let staged = stage(text)?;
        let result = self.session.commit(state, || {
            if !self.active.swap(false, Ordering::AcqRel) {
                return Err(AppError::conflict("copy no longer active"));
            }
            transfer(staged)
        })?;
        let usage = match result {
            None => Usage::Draft,
            Some(Ok(usage)) => Usage::Recorded(usage.usage_count),
            Some(Err(_)) => Usage::Failed,
        };
        Ok(Receipt { usage, warnings })
    }
}

fn format_text(
    system: Option<String>,
    user: String,
    messages: Vec<prompthub_core::models::PromptMessage>,
) -> Result<String, AppError> {
    if messages.is_empty() {
        return Ok(match system.filter(|value| !value.trim().is_empty()) {
            None => user,
            Some(system) => format!("[System]\n{system}\n\n[User]\n{user}"),
        });
    }
    let labeled = messages.iter().any(|message| message.role != "user");
    let mut text = String::new();
    for (index, message) in messages.into_iter().enumerate() {
        if index != 0 {
            text.push_str("\n\n");
        }
        if labeled {
            text.push_str(match message.role.as_str() {
                "system" => "[System]\n",
                "user" => "[User]\n",
                "assistant" => "[Assistant]\n",
                _ => return Err(AppError::validation("unknown chat role")),
            });
        }
        text.push_str(&message.content);
    }
    Ok(text)
}

impl Request {
    pub fn new(authorization: AuthorizationSnapshot, source: Source) -> Self {
        Self {
            authorization,
            source,
            active: Arc::new(AtomicBool::new(true)),
        }
    }

    pub fn cancel(&self) {
        self.active.store(false, Ordering::Release);
    }

    fn prepare(&self, state: &AppState) -> Result<(Session, Definition), AppError> {
        if !self.active.load(Ordering::Acquire) {
            return Err(AppError::conflict("copy no longer active"));
        }
        let (session, mut definition) =
            prompt_copy::prepare(state, self.authorization, &self.source)?;
        complete_variables(&definition.parts, &mut definition.variables);
        Ok((session, definition))
    }

    // Release admission and the connection before displaying any fields. Copy
    // always prepares afresh; a preview never grants clipboard authority.
    pub fn preview(&self, state: &AppState, mut values: Values) -> Result<Preview, AppError> {
        let (_, mut definition) = self.prepare(state)?;
        let variables = std::mem::take(&mut definition.variables);
        apply_defaults(&mut values, &variables);
        let parts = definition.render(&values);
        Ok(Preview {
            variables,
            text: format_text(parts.system_prompt, parts.user_prompt, parts.messages)?,
        })
    }

    pub fn resolve(&self, state: &AppState, mut values: Values) -> Result<Step, AppError> {
        let (session, mut definition) = self.prepare(state)?;
        let missing = |field: &Variable| {
            field.required
                && values
                    .get(&field.name)
                    .or(field.default_value.as_ref())
                    .is_none_or(|value| value.trim().is_empty())
        };
        if definition.variables.iter().any(missing) {
            // Keep explicit editor values but read defaults from the newly
            // expanded definition when the user submits the form.
            definition.variables.retain(missing);
            return Ok(Step::Fill(definition.variables, values));
        }
        apply_defaults(&mut values, &definition.variables);
        Ok(Step::Ready(Box::new(Payload {
            session,
            parts: definition.render(&values),
            active: self.active.clone(),
        })))
    }
}

fn apply_defaults(values: &mut Values, variables: &[Variable]) {
    for field in variables {
        if let Some(default) = field
            .default_value
            .as_ref()
            .filter(|value| !value.is_empty())
            && !values.contains_key(&field.name)
        {
            values.insert(field.name.clone(), default.clone());
        }
    }
}

// A referenced prompt can introduce placeholders not declared on the source.
// Match the editor's name grammar, retaining any explicit optional declarations.
pub(crate) fn complete_variables<'a>(parts: &'a PromptCopy, fields: &mut Vec<Variable>) {
    let mut known: HashSet<_> = fields.iter().map(|field| field.name.as_str()).collect();
    let mut added = Vec::new();
    let mut scan = |mut text: &'a str| {
        while let Some((_, tail)) = text.split_once("{{") {
            let Some((inner, rest)) = tail.split_once("}}") else {
                break;
            };
            text = rest;
            let name = inner.split(':').next().unwrap_or_default().trim();
            if !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
                && known.insert(name)
            {
                added.push(Variable {
                    name: name.into(),
                    r#type: "text".into(),
                    label: None,
                    default_value: None,
                    options: None,
                    required: true,
                });
            }
        }
    };
    if parts.messages.is_empty() {
        if let Some(system) = &parts.system_prompt {
            scan(system);
        }
        scan(&parts.user_prompt);
    } else {
        for message in &parts.messages {
            scan(&message.content);
        }
    }
    fields.extend(added);
}
