use nsh_core::{
    element::KeyOptions,
    keymap::{Key, Keystroke, Modifiers, When},
    platform::Os,
};
use prompthub_core::{
    error::AppError,
    services::window::{Shortcut, ShortcutMode, ShortcutRegistry, normalize_accelerator},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Show,
    NewPrompt,
    Dashboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub action: Action,
    pub mode: ShortcutMode,
    pub stroke: Keystroke,
}

// Legacy shortcuts also accepted DOM code names for these printable keys.
fn key_name(token: &str) -> &str {
    match token {
        "backquote" => "`",
        "backslash" => "\\",
        "bracketleft" => "[",
        "bracketright" => "]",
        "comma" => ",",
        "equal" => "=",
        "period" => ".",
        "quote" => "'",
        "semicolon" => ";",
        "slash" => "/",
        _ => token
            .strip_prefix("key")
            .filter(|s| s.len() == 1 && s.as_bytes()[0].is_ascii_alphabetic())
            .or_else(|| {
                token
                    .strip_prefix("digit")
                    .filter(|s| s.len() == 1 && s.as_bytes()[0].is_ascii_digit())
            })
            .unwrap_or(token),
    }
}

impl Binding {
    pub fn parse(action: Action, mode: ShortcutMode, raw: &str) -> Result<Self, AppError> {
        let invalid = || AppError::validation("Invalid shortcut");
        let normalized = normalize_accelerator(raw).ok_or_else(invalid)?;
        // Core accepts tokens in any order. Resolve platform aliases before
        // comparing, and let NSH parse the non-modifier key exactly once.
        let mut modifiers = Modifiers::default();
        let mut key = None;
        for token in normalized.split('+') {
            match token {
                "ctrl" => modifiers.ctrl = true,
                "alt" | "opt" => modifiers.alt = true,
                "shift" => modifiers.shift = true,
                "cmd" | "super" => modifiers.cmd = true,
                "mod" | "cmdorctrl" | "commandorcontrol" | "cmdorcontrol" | "commandorctrl" => {
                    if cfg!(target_os = "macos") {
                        modifiers.cmd = true;
                    } else {
                        modifiers.ctrl = true;
                    }
                }
                name if key.is_none() => {
                    let parsed =
                        Keystroke::parse_with(key_name(name), false).map_err(|_| invalid())?;
                    key = Some(parsed.key);
                }
                _ => return Err(invalid()),
            }
        }
        let stroke = Keystroke {
            modifiers,
            key: key.ok_or_else(invalid)?,
        };
        let os = if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Windows
        };
        let primary = Modifiers {
            ctrl: os != Os::MacOs,
            cmd: os == Os::MacOs,
            ..Default::default()
        };
        let theme = Modifiers {
            shift: true,
            ..primary
        };
        if stroke.reserved(os).is_some()
            || (modifiers == primary
                && matches!(stroke.key, Key::Char('s' | 'n' | 'f' | 'k') | Key::Enter))
            || (modifiers == theme && stroke.key == Key::Char('l'))
        {
            return Err(AppError::conflict("Reserved desktop shortcut"));
        }
        if !modifiers.holds_shortcut() && !matches!(stroke.key, Key::F(_)) {
            return Err(invalid());
        }
        Ok(Self {
            action,
            mode,
            stroke,
        })
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plan(Vec<Binding>);

impl Plan {
    pub fn new(rows: Vec<Binding>) -> Result<Self, AppError> {
        let mut registry = ShortcutRegistry::new();
        for row in &rows {
            registry.register(Shortcut {
                action: match row.action {
                    Action::Show => "show",
                    Action::NewPrompt => "newPrompt",
                    Action::Dashboard => "dashboard",
                }
                .into(),
                accelerator: row.stroke.to_string(),
                mode: row.mode,
            })?;
        }
        Ok(Self(rows))
    }

    pub fn bindings(&self) -> &[Binding] {
        &self.0
    }

    pub fn global(&self) -> impl Iterator<Item = &Binding> {
        self.0.iter().filter(|row| row.mode == ShortcutMode::Global)
    }

    pub fn local(&self, enabled: bool) -> impl Iterator<Item = &Binding> {
        self.0
            .iter()
            .filter(move |row| enabled && row.mode == ShortcutMode::Local)
    }
}

pub fn local_options() -> KeyOptions {
    KeyOptions {
        when: When::NotEditing,
        repeat: false,
        ..Default::default()
    }
}
