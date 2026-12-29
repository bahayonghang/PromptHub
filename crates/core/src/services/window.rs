//! Desktop policy for close actions, tray labels, shortcuts, notifications,
//! runtime paths and cache access (Req 20). OS integration lives in the desktop.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::AppError;
use crate::state::RuntimePaths;

// ===========================================================================
// Constants
// ===========================================================================

/// Maximum number of keyboard shortcuts that may be registered (Req 20.6).
pub const MAX_SHORTCUTS: usize = 50;
/// Maximum notification title length, in characters (Req 20.7).
pub const MAX_NOTIFICATION_TITLE: usize = 256;
/// Maximum notification body length, in characters (Req 20.7).
pub const MAX_NOTIFICATION_BODY: usize = 1000;

/// The saved policy applied when the user closes a window (Req 20.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseAction {
    /// Ask the user whether to hide the window or exit.
    Ask,
    /// Hide the window and keep the application running.
    Minimize,
    /// Terminate the application.
    Exit,
}

impl CloseAction {
    /// Canonical persisted form (`ask` | `minimize` | `exit`).
    pub fn as_str(self) -> &'static str {
        match self {
            CloseAction::Ask => "ask",
            CloseAction::Minimize => "minimize",
            CloseAction::Exit => "exit",
        }
    }
}

/// Parses a close-action string (`ask` | `minimize` | `exit`) into a
/// [`CloseAction`], rejecting anything else with `VALIDATION` (Req 20.4).
pub fn parse_close_action(raw: &str) -> Result<CloseAction, AppError> {
    match raw.trim().to_lowercase().as_str() {
        "ask" => Ok(CloseAction::Ask),
        "minimize" => Ok(CloseAction::Minimize),
        "exit" => Ok(CloseAction::Exit),
        other => Err(AppError::validation(format!(
            "unknown close action `{other}`; expected ask, minimize, or exit"
        ))),
    }
}

/// Native tray menu labels for Show / Exit, keyed by `settings.language`.
///
/// The desktop rebuilds the tray menu when the language changes. Unknown
/// language codes use English (Req 20, 21.1).
pub fn tray_menu_labels(language: &str) -> (&'static str, &'static str) {
    match language {
        "zh" => ("显示 PromptHub", "退出"),
        "zh-TW" => ("顯示 PromptHub", "結束"),
        "ja" => ("PromptHub を表示", "終了"),
        "fr" => ("Afficher PromptHub", "Quitter"),
        "de" => ("PromptHub anzeigen", "Beenden"),
        "es" => ("Mostrar PromptHub", "Salir"),
        _ => ("Show PromptHub", "Exit"),
    }
}

// ===========================================================================
// Keyboard shortcuts (Req 20.6, 20.11 — Property 40)
// ===========================================================================

/// Whether a shortcut fires globally or only while the window has focus (Req 20.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutMode {
    /// Fires regardless of which application has focus.
    Global,
    /// Fires only while the application window has focus.
    Local,
}

/// A single keyboard shortcut: an action identifier, the accelerator (key
/// combination) it is bound to, and its firing mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    /// The action to dispatch when this shortcut fires.
    pub action: String,
    /// The key combination, e.g. `CmdOrCtrl+Shift+K`.
    pub accelerator: String,
    /// Whether this is a global or local shortcut.
    pub mode: ShortcutMode,
}

/// Normalizes an accelerator string so equivalent key combinations compare equal.
///
/// Lowercases each `+`-separated token, canonicalizes common modifier aliases
/// (`control`→`ctrl`, `command`→`cmd`, `option`→`alt`, `super`/`meta`/`win`/
/// `windows`→`super`), then sorts and de-duplicates the tokens. This makes
/// `Ctrl+Shift+A`, `shift+control+a`, and `A+Ctrl+Shift` all collide for conflict
/// detection. Returns `None` for an empty accelerator or one with an empty token
/// (e.g. a trailing `+`).
pub fn normalize_accelerator(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut tokens: Vec<String> = Vec::new();
    for part in trimmed.split('+') {
        let token = part.trim().to_lowercase();
        if token.is_empty() {
            return None;
        }
        let canonical = match token.as_str() {
            "control" | "ctrl" => "ctrl",
            "command" | "cmd" => "cmd",
            "option" | "alt" => "alt",
            "super" | "meta" | "win" | "windows" => "super",
            other => other,
        };
        tokens.push(canonical.to_string());
    }
    tokens.sort();
    tokens.dedup();
    Some(tokens.join("+"))
}

/// The set of keyboard shortcuts the application has accepted.
///
/// Conflict is defined on the **normalized accelerator**: two shortcuts conflict
/// when they bind the same key combination. The registry enforces the
/// [`MAX_SHORTCUTS`] cap and the conflict rule from Property 40.
#[derive(Debug, Clone, Default)]
pub struct ShortcutRegistry {
    /// Map from normalized accelerator to the registered shortcut.
    entries: BTreeMap<String, Shortcut>,
}

impl ShortcutRegistry {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    /// Number of registered shortcuts.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the registry holds no shortcuts.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether `accelerator` (after normalization) is already registered.
    pub fn contains_accelerator(&self, accelerator: &str) -> bool {
        normalize_accelerator(accelerator).is_some_and(|norm| self.entries.contains_key(&norm))
    }

    /// Returns the registered shortcuts, ordered by normalized accelerator.
    pub fn shortcuts(&self) -> Vec<Shortcut> {
        self.entries.values().cloned().collect()
    }

    /// Registers a single shortcut.
    ///
    /// On success the shortcut is added and `Ok(())` is returned. On failure the
    /// registry is **left exactly as it was** (Property 40):
    ///
    /// - an empty/malformed accelerator → `VALIDATION`;
    /// - an accelerator that conflicts with an already-registered one →
    ///   `CONFLICT` (Req 20.11);
    /// - exceeding the [`MAX_SHORTCUTS`] cap with a new accelerator → `VALIDATION`.
    pub fn register(&mut self, shortcut: Shortcut) -> Result<(), AppError> {
        let normalized = normalize_accelerator(&shortcut.accelerator).ok_or_else(|| {
            AppError::validation(format!(
                "invalid shortcut accelerator `{}`",
                shortcut.accelerator
            ))
        })?;

        if self.entries.contains_key(&normalized) {
            return Err(AppError::conflict(format!(
                "shortcut accelerator `{}` conflicts with an already-registered shortcut",
                shortcut.accelerator
            )));
        }

        if self.entries.len() >= MAX_SHORTCUTS {
            return Err(AppError::validation(format!(
                "cannot register more than {MAX_SHORTCUTS} shortcuts"
            )));
        }

        self.entries.insert(normalized, shortcut);
        Ok(())
    }
}

// ===========================================================================
// Notifications (Req 20.7, 20.13)
// ===========================================================================

/// A validated notification ready for OS delivery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationPayload {
    /// Notification title (≤ [`MAX_NOTIFICATION_TITLE`] characters).
    pub title: String,
    /// Notification body (≤ [`MAX_NOTIFICATION_BODY`] characters).
    pub body: String,
}

/// Validates a notification's title and body lengths (Req 20.7).
///
/// Lengths are measured in Unicode scalar values (`char`s). A title longer than
/// [`MAX_NOTIFICATION_TITLE`] or a body longer than [`MAX_NOTIFICATION_BODY`] is
/// rejected with `VALIDATION`; the boundary lengths are accepted.
pub fn validate_notification(title: &str, body: &str) -> Result<NotificationPayload, AppError> {
    let title_len = title.chars().count();
    if title_len > MAX_NOTIFICATION_TITLE {
        return Err(AppError::validation(format!(
            "notification title exceeds {MAX_NOTIFICATION_TITLE} characters (was {title_len})"
        )));
    }
    let body_len = body.chars().count();
    if body_len > MAX_NOTIFICATION_BODY {
        return Err(AppError::validation(format!(
            "notification body exceeds {MAX_NOTIFICATION_BODY} characters (was {body_len})"
        )));
    }
    Ok(NotificationPayload {
        title: title.to_string(),
        body: body.to_string(),
    })
}

/// The error returned when the operating system denies notification permission
/// (Req 20.13).
pub fn notification_permission_denied() -> AppError {
    AppError::unauthorized("notifications are not permitted by the operating system")
}

// ===========================================================================
// Runtime paths (Req 20.9)
// ===========================================================================

/// Absolute filesystem paths displayed in system settings (Req 20.9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimePathsReport {
    /// The data directory.
    pub data: String,
    /// The SQLite database file path.
    pub database: String,
    /// The media directory.
    pub media: String,
    /// The rule files directory.
    pub rule: String,
    /// The backup archives directory.
    pub backup: String,
    /// The log directory.
    pub log: String,
}

/// Returns the SQLite database file path within the data directory.
///
/// Reuses the Data_Path_Manager's convention so the runtime-paths report (Req
/// 20.9) and the startup sequence agree on the database location (Req 23.2).
pub fn database_path(paths: &RuntimePaths) -> PathBuf {
    crate::services::data_path::database_path(paths)
}

/// Builds the runtime-paths report from the resolved [`RuntimePaths`] (Req 20.9).
pub fn get_runtime_paths(paths: &RuntimePaths) -> RuntimePathsReport {
    RuntimePathsReport {
        data: path_string(&paths.data),
        database: path_string(&database_path(paths)),
        media: path_string(&paths.media),
        rule: path_string(&paths.rule),
        backup: path_string(&paths.backup),
        log: path_string(&paths.log),
    }
}

/// Formats a path for display, never for opening a file.
fn path_string(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

// ===========================================================================
// Cache size / clear (Req 20.8)
// ===========================================================================

pub(crate) struct CacheDirectory {
    path: PathBuf,
    #[cfg(windows)]
    _guard: fs::File,
}

impl CacheDirectory {
    /// A missing cache is empty, but a file, symlink or junction must never be
    /// treated as the cache directory.
    pub(crate) fn open(path: PathBuf) -> Result<Option<Self>, AppError> {
        let unreadable = |_| AppError::io("Cannot inspect the cache directory");
        let invalid = || AppError::validation("Cache must be an ordinary directory");
        #[cfg(windows)]
        let guard = {
            use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES,
                FILE_SHARE_READ,
            };
            // Inspect the handle itself and deny write/delete sharing until the
            // last operation finishes, so the directory cannot be swapped out.
            let handle = match fs::File::options()
                .access_mode(FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
                .share_mode(FILE_SHARE_READ)
                .open(&path)
            {
                Ok(handle) => handle,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(unreadable(e)),
            };
            let info = handle.metadata().map_err(unreadable)?;
            if !info.is_dir() || info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err(invalid());
            }
            handle
        };
        #[cfg(not(windows))]
        match path.symlink_metadata() {
            Ok(info) if !info.is_dir() => return Err(invalid()),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(unreadable(e)),
        }
        Ok(Some(Self {
            path,
            #[cfg(windows)]
            _guard: guard,
        }))
    }

    pub(crate) fn size(&self) -> u64 {
        get_cache_size(&self.path)
    }

    /// Remove the contents but leave the cache directory in place (Req 20.8).
    pub(crate) fn clear(&self) -> Result<(), AppError> {
        for entry in fs::read_dir(&self.path)
            .map_err(|e| AppError::io(format!("failed to read cache directory: {e}")))?
        {
            let entry =
                entry.map_err(|e| AppError::io(format!("failed to read cache entry: {e}")))?;
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|e| AppError::io(format!("failed to determine cache entry type: {e}")))?;
            if file_type.is_dir() {
                fs::remove_dir_all(&path)
                    .map_err(|e| AppError::io(format!("failed to remove cache directory: {e}")))?;
            } else {
                fs::remove_file(&path)
                    .map_err(|e| AppError::io(format!("failed to remove cache file: {e}")))?;
            }
        }
        Ok(())
    }
}

/// Sum nested files, skipping unreadable entries.
fn get_cache_size(dir: &Path) -> u64 {
    let mut total = 0u64;
    let Ok(entries) = fs::read_dir(dir) else {
        return total;
    };
    for entry in entries.flatten() {
        match entry.file_type() {
            Ok(ft) if ft.is_dir() => total += get_cache_size(&entry.path()),
            Ok(ft) if ft.is_file() => {
                if let Ok(meta) = entry.metadata() {
                    total += meta.len();
                }
            }
            _ => {}
        }
    }
    total
}

// ===========================================================================
// Open / reveal path existence (Req 20.10, 20.12)
// ===========================================================================

const BLOCKED_EXECUTABLE_EXTENSIONS: &[&str] = &["exe", "bat", "cmd", "ps1", "msi", "com", "scr"];

fn reject_executable_suffix(path: &Path) -> Result<(), AppError> {
    let blocked = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            BLOCKED_EXECUTABLE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
        });
    if blocked {
        Err(AppError::validation(format!(
            "opening executable path `{}` is not allowed",
            path.display()
        )))
    } else {
        Ok(())
    }
}

/// Opens `path` after the RuntimePaths allowlist and executable-suffix checks.
///
/// `opener` is injected so tests can record the allowed path without spawning
/// a process. The desktop supplies the platform-specific opener.
pub fn open_runtime_path(
    path: &Path,
    runtime_paths: &RuntimePaths,
    opener: impl FnOnce(&Path) -> Result<(), AppError>,
) -> Result<(), AppError> {
    reject_executable_suffix(path)?;
    let canonical =
        crate::services::data_path::ensure_existing_under_runtime_paths(path, runtime_paths)?;
    reject_executable_suffix(&canonical)?;
    opener(&canonical)
}

// ===========================================================================
// Platform capability degradation (Req 23.4, 23.5)
// ===========================================================================

/// Desktop integration checked before an OS operation (Req 23.4, 23.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformFeature {
    /// Launch-on-login (autostart) integration.
    AutoLaunch,
    /// System tray / status-bar icon integration.
    Tray,
    /// Global/local keyboard shortcut registration.
    Shortcuts,
    /// System notification display.
    Notifications,
}

impl PlatformFeature {
    /// A stable, human-readable label identifying the feature (Req 23.5).
    pub fn label(self) -> &'static str {
        match self {
            PlatformFeature::AutoLaunch => "auto-launch",
            PlatformFeature::Tray => "tray",
            PlatformFeature::Shortcuts => "shortcuts",
            PlatformFeature::Notifications => "notifications",
        }
    }
}

/// Platform support does not imply that the user granted permission or
/// that the current session has a working tray (Req 23.4, 23.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformCapabilities {
    /// Whether launch-on-login is available.
    pub auto_launch: bool,
    /// Whether system-tray integration is available.
    pub tray: bool,
    /// Whether keyboard-shortcut registration is available.
    pub shortcuts: bool,
    /// Whether system notifications are available.
    pub notifications: bool,
}

impl PlatformCapabilities {
    /// A descriptor with every feature available.
    pub const ALL_AVAILABLE: PlatformCapabilities = PlatformCapabilities {
        auto_launch: true,
        tray: true,
        shortcuts: true,
        notifications: true,
    };

    /// A descriptor with every feature unavailable.
    pub const NONE_AVAILABLE: PlatformCapabilities = PlatformCapabilities {
        auto_launch: false,
        tray: false,
        shortcuts: false,
        notifications: false,
    };

    /// Whether `feature` is available on this platform.
    pub fn is_available(self, feature: PlatformFeature) -> bool {
        match feature {
            PlatformFeature::AutoLaunch => self.auto_launch,
            PlatformFeature::Tray => self.tray,
            PlatformFeature::Shortcuts => self.shortcuts,
            PlatformFeature::Notifications => self.notifications,
        }
    }
}

/// Identify an unavailable integration without aborting startup (Req 23.5).
pub fn capability_unavailable_error(feature: PlatformFeature) -> AppError {
    AppError::capability_unavailable(format!(
        "{} is not supported on this platform",
        feature.label()
    ))
}

/// Report the integrations supported by this build target (Req 23.4, 23.5).
pub fn probe_capabilities() -> PlatformCapabilities {
    probe_capabilities_for(std::env::consts::OS)
}

/// The pure core of [`probe_capabilities`]: maps an operating-system identifier
/// (as produced by [`std::env::consts::OS`]) to the platform capability
/// descriptor.
fn probe_capabilities_for(os: &str) -> PlatformCapabilities {
    match os {
        "windows" | "macos" | "linux" => PlatformCapabilities::ALL_AVAILABLE,
        _ => PlatformCapabilities::NONE_AVAILABLE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tempfile::TempDir;

    // --- close action (Req 20.4) ---

    #[test]
    fn parse_close_action_accepts_known_values() {
        assert_eq!(parse_close_action("ask").unwrap(), CloseAction::Ask);
        assert_eq!(
            parse_close_action("MINIMIZE").unwrap(),
            CloseAction::Minimize
        );
        assert_eq!(parse_close_action(" exit ").unwrap(), CloseAction::Exit);
    }

    #[test]
    fn parse_close_action_rejects_unknown_value() {
        let err = parse_close_action("quit").unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
    }

    #[test]
    fn tray_menu_labels_cover_shipped_locales_and_fall_back_to_english() {
        assert_eq!(tray_menu_labels("en"), ("Show PromptHub", "Exit"));
        assert_eq!(tray_menu_labels("zh"), ("显示 PromptHub", "退出"));
        assert_eq!(tray_menu_labels("zh-TW"), ("顯示 PromptHub", "結束"));
        assert_eq!(tray_menu_labels("ja"), ("PromptHub を表示", "終了"));
        assert_eq!(tray_menu_labels("fr"), ("Afficher PromptHub", "Quitter"));
        assert_eq!(tray_menu_labels("de"), ("PromptHub anzeigen", "Beenden"));
        assert_eq!(tray_menu_labels("es"), ("Mostrar PromptHub", "Salir"));
        assert_eq!(tray_menu_labels("pt"), ("Show PromptHub", "Exit"));
        assert_eq!(tray_menu_labels(""), ("Show PromptHub", "Exit"));
    }

    // --- accelerator normalization ---

    #[test]
    fn normalize_treats_reordered_and_aliased_modifiers_as_equal() {
        let a = normalize_accelerator("Ctrl+Shift+A").unwrap();
        let b = normalize_accelerator("shift+control+a").unwrap();
        let c = normalize_accelerator("A+Ctrl+Shift").unwrap();
        assert_eq!(a, b);
        assert_eq!(a, c);
    }

    #[test]
    fn normalize_distinguishes_different_keys() {
        assert_ne!(
            normalize_accelerator("Ctrl+A"),
            normalize_accelerator("Ctrl+B")
        );
    }

    #[test]
    fn normalize_rejects_empty_and_trailing_plus() {
        assert!(normalize_accelerator("").is_none());
        assert!(normalize_accelerator("   ").is_none());
        assert!(normalize_accelerator("Ctrl+").is_none());
    }

    // --- shortcut registry (Req 20.6, 20.11 — Property 40) ---

    fn shortcut(action: &str, accelerator: &str, mode: ShortcutMode) -> Shortcut {
        Shortcut {
            action: action.into(),
            accelerator: accelerator.into(),
            mode,
        }
    }

    #[test]
    fn register_adds_a_shortcut() {
        let mut reg = ShortcutRegistry::new();
        reg.register(shortcut("a", "Ctrl+A", ShortcutMode::Global))
            .unwrap();
        assert_eq!(reg.len(), 1);
        assert!(reg.contains_accelerator("ctrl+a"));
    }

    #[test]
    fn register_conflict_returns_conflict_and_preserves_prior_set() {
        let mut reg = ShortcutRegistry::new();
        reg.register(shortcut("a", "Ctrl+A", ShortcutMode::Global))
            .unwrap();
        let before = reg.shortcuts();

        // A reordered/aliased equivalent of the same accelerator conflicts.
        let err = reg
            .register(shortcut("b", "A+Control", ShortcutMode::Local))
            .unwrap_err();
        assert_eq!(err.code_str(), "CONFLICT");
        // The previously registered set is unchanged (Property 40).
        assert_eq!(reg.shortcuts(), before);
        assert_eq!(reg.len(), 1);
    }

    #[test]
    fn register_rejects_invalid_accelerator() {
        let mut reg = ShortcutRegistry::new();
        let err = reg
            .register(shortcut("a", "Ctrl+", ShortcutMode::Global))
            .unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
        assert!(reg.is_empty());
    }

    #[test]
    fn register_enforces_fifty_shortcut_cap() {
        let mut reg = ShortcutRegistry::new();
        for i in 0..MAX_SHORTCUTS {
            reg.register(shortcut(
                &format!("a{i}"),
                &format!("Ctrl+F{i}"),
                ShortcutMode::Local,
            ))
            .unwrap();
        }
        assert_eq!(reg.len(), MAX_SHORTCUTS);
        // The 51st distinct shortcut is rejected and the set is unchanged.
        let err = reg
            .register(shortcut("overflow", "Ctrl+Alt+Z", ShortcutMode::Local))
            .unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
        assert_eq!(reg.len(), MAX_SHORTCUTS);
    }

    // --- notifications (Req 20.7, 20.13) ---

    #[test]
    fn validate_notification_accepts_boundary_lengths() {
        let title = "t".repeat(MAX_NOTIFICATION_TITLE);
        let body = "b".repeat(MAX_NOTIFICATION_BODY);
        let payload = validate_notification(&title, &body).unwrap();
        assert_eq!(payload.title.chars().count(), MAX_NOTIFICATION_TITLE);
        assert_eq!(payload.body.chars().count(), MAX_NOTIFICATION_BODY);
    }

    #[test]
    fn validate_notification_rejects_long_title() {
        let title = "t".repeat(MAX_NOTIFICATION_TITLE + 1);
        let err = validate_notification(&title, "body").unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
    }

    #[test]
    fn validate_notification_rejects_long_body() {
        let body = "b".repeat(MAX_NOTIFICATION_BODY + 1);
        let err = validate_notification("title", &body).unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
    }

    #[test]
    fn notification_permission_denied_is_structured_error() {
        let err = notification_permission_denied();
        assert_eq!(err.code_str(), "UNAUTHORIZED");
    }

    // --- runtime paths (Req 20.9) ---

    fn sample_paths(base: &Path) -> RuntimePaths {
        RuntimePaths {
            data: base.join("data"),
            media: base.join("media"),
            rule: base.join("rule"),
            backup: base.join("backup"),
            log: base.join("log"),
        }
    }

    #[test]
    fn get_runtime_paths_reports_all_directories_and_db() {
        let base = Path::new("/app");
        let paths = sample_paths(base);
        let report = get_runtime_paths(&paths);
        assert_eq!(report.data, path_string(&paths.data));
        assert_eq!(report.media, path_string(&paths.media));
        assert_eq!(report.rule, path_string(&paths.rule));
        assert_eq!(report.backup, path_string(&paths.backup));
        assert_eq!(report.log, path_string(&paths.log));
        assert_eq!(
            report.database,
            path_string(&paths.data.join("prompthub.db"))
        );
    }

    // --- open / reveal existence (Req 20.10, 20.12) ---

    #[test]
    fn open_runtime_path_rejects_missing_target_without_spawning() {
        let tmp = TempDir::new().unwrap();
        let paths = test_runtime_paths(&tmp);
        let err = open_runtime_path(&paths.media.join("missing"), &paths, |_| {
            panic!("opener must not run for a missing file");
        })
        .unwrap_err();
        assert_eq!(err.code_str(), "NOT_FOUND");
    }

    fn test_runtime_paths(tmp: &TempDir) -> RuntimePaths {
        let paths = crate::services::data_path::resolve_runtime_paths(tmp.path());
        crate::services::data_path::ensure_directories(&paths).unwrap();
        paths
    }

    #[test]
    fn open_runtime_path_rejects_os_executable_without_spawning() {
        let tmp = TempDir::new().unwrap();
        let paths = test_runtime_paths(&tmp);
        let forbidden = if cfg!(windows) {
            PathBuf::from(r"C:\Windows\System32\cmd.exe")
        } else {
            PathBuf::from("/bin/sh")
        };
        let err = open_runtime_path(&forbidden, &paths, |_| {
            panic!("opener must not run for a blocked executable");
        })
        .unwrap_err();
        assert!(
            err.code_str() == "VALIDATION" || err.code_str() == "NOT_FOUND",
            "{}",
            err.code_str()
        );
    }

    #[test]
    fn open_runtime_path_allows_file_under_media_via_injected_opener() {
        let tmp = TempDir::new().unwrap();
        let paths = test_runtime_paths(&tmp);
        let file = paths.media.join("photo.png");
        fs::write(&file, b"img").unwrap();
        let mut opened = None;
        open_runtime_path(&file, &paths, |allowed| {
            opened = Some(allowed.to_path_buf());
            Ok(())
        })
        .unwrap();
        assert_eq!(opened.unwrap(), file.canonicalize().unwrap());
    }

    #[test]
    fn open_runtime_path_rejects_executable_suffix_under_media() {
        let tmp = TempDir::new().unwrap();
        let paths = test_runtime_paths(&tmp);
        let exe = paths.media.join("payload.EXE");
        fs::write(&exe, b"x").unwrap();
        let err = open_runtime_path(&exe, &paths, |_| {
            panic!("opener must not run for an executable suffix");
        })
        .unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
    }

    // --- platform capability degradation (Req 23.4, 23.5) ---

    #[test]
    fn desktop_platforms_support_every_feature() {
        for os in ["windows", "macos", "linux"] {
            let caps = probe_capabilities_for(os);
            assert_eq!(caps, PlatformCapabilities::ALL_AVAILABLE, "for {os}");
        }
    }

    #[test]
    fn unknown_platform_degrades_every_feature_without_aborting() {
        let caps = probe_capabilities_for("haiku");
        assert_eq!(caps, PlatformCapabilities::NONE_AVAILABLE);
    }

    #[test]
    fn probe_capabilities_matches_the_host_os() {
        assert_eq!(
            probe_capabilities(),
            probe_capabilities_for(std::env::consts::OS)
        );
    }

    #[test]
    fn capability_checks_are_independent() {
        let caps = PlatformCapabilities {
            auto_launch: true,
            tray: false,
            shortcuts: true,
            notifications: false,
        };
        assert!(caps.is_available(PlatformFeature::Shortcuts));
        assert!(!caps.is_available(PlatformFeature::Notifications));
        assert!(caps.is_available(PlatformFeature::AutoLaunch));
        assert!(!caps.is_available(PlatformFeature::Tray));
    }

    #[test]
    fn capability_unavailable_error_is_structured_and_identifies_feature() {
        let err = capability_unavailable_error(PlatformFeature::Tray);
        assert_eq!(err.code_str(), "CAPABILITY_UNAVAILABLE");
        assert!(err.message.contains("tray"));
    }
}
