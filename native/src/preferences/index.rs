//! Search only catalog strings. Never index a draft, a persisted value, a
//! rendered accessibility subtree, or a worker's status/error message.
use nsh_core::desktop::WindowMode;
use prompthub_native::{
    locale::LibraryText,
    routes::{DESTINATIONS, Destination, Location},
};

crate::catalog!(
    CopyText,
    "finder",
    find,
    clear,
    empty,
    language_hint,
    auto_hint,
    minimized_hint,
    family_hint,
    mode_hint,
    variant_hint,
    accent_hint,
    glass_hint,
    zoom_hint,
    contrast_hint,
    size_hint,
    spacing_hint,
    window_title,
    window_hint,
    close_hint,
    quit_hint,
    cache_hint,
    path_list_hint,
    need_unlock,
    need_webdav,
    need_s3,
    need_font,
    notify_hint,
    action_hint,
    key_hint
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Language,
    AutoSave,
    Launch,
    Minimized,
    Zoom,
    Contrast,
    Family,
    Mode,
    Variant,
    Accent,
    Backdrop,
    Glass,
    Size,
    Density,
    Fonts,
    AddFont,
    FontSearch,
    ResetFonts,
    Earlier,
    Later,
    RemoveFont,
    Setup,
    Unlock,
    Lock,
    Change,
    Current,
    Password,
    Confirm,
    Bundle,
    Import,
    ImportPolicy,
    Provider,
    Endpoint,
    Username,
    Secret,
    Region,
    Bucket,
    AccessKey,
    SecretKey,
    Test,
    Save,
    Zip,
    Data,
    Media,
    Rule,
    Create,
    Refresh,
    Restore,
    Delete,
    Destination,
    Preview,
    Scan,
    WindowMin,
    WindowMax,
    Fullscreen,
    WindowClose,
    Quit,
    Version,
    SystemRefresh,
    Close,
    Login,
    Notifications,
    Cache,
    DataFolder,
    Database,
    MediaFolder,
    RulesFolder,
    BackupsFolder,
    Logs,
    Action,
    Scope,
    Keys,
    Active,
    Licenses,
    Channel,
    Check,
}

#[derive(Clone, Copy)]
pub(crate) struct Hit {
    pub item: Item,
    pub route: &'static Destination,
    pub title: &'static str,
    pub detail: &'static str,
    pub option: Option<usize>,
    pub prerequisite: Option<&'static str>,
}

pub(crate) fn matches(
    query: &str,
    tag: &str,
    family: &str,
    window_mode: WindowMode,
    unlocked: bool,
    backdrop_supported: bool,
) -> Vec<Hit> {
    use Item::*;
    let mut hits = Vec::new();
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return hits;
    }
    let matches = |s: &str| {
        if query.is_ascii() {
            s.as_bytes()
                .windows(query.len())
                .any(|part| part.eq_ignore_ascii_case(query.as_bytes()))
        } else {
            s.contains(&query) || s.to_lowercase().contains(&query)
        }
    };
    let text = CopyText::for_tag(tag);
    let copy = LibraryText::for_tag(tag);
    for route in DESTINATIONS.iter().filter(|d| d.settings_section.is_some()) {
        let category = matches((route.title)(copy));
        let w = super::Words::for_tag(tag);
        let mut add = |item,
                       title: &'static str,
                       detail: &'static str,
                       options: &[&'static str]| {
            let prerequisite = match item {
                Variant if family != "catppuccin" => Some(text.variant_hint),
                Accent if family == "airy-glass" => Some(text.accent_hint),
                Glass if family != "airy-glass" => Some(text.glass_hint),
                Backdrop if family != "airy-glass" => Some(text.glass_hint),
                Backdrop if !backdrop_supported => Some(w.unsupported),
                Change | Lock if !unlocked => Some(text.need_unlock),
                Unlock | Setup if unlocked => Some(crate::privacy::Words::for_tag(tag).unlocked),
                _ => None,
            };
            let group = match item {
                Language | AutoSave => Some(copy.editing),
                Launch | Minimized | WindowMin | WindowMax | Fullscreen | WindowClose | Close
                | Login | Quit => Some(copy.startup),
                SystemRefresh | Notifications | Cache | DataFolder | Database | MediaFolder
                | RulesFolder | BackupsFolder | Logs => Some(copy.system),
                Version | Licenses | Channel | Check => Some(copy.updates),
                Zoom | Contrast | Fonts | AddFont | FontSearch | ResetFonts | Earlier | Later
                | RemoveFont => Some(copy.reading),
                Family | Mode | Variant | Accent | Backdrop | Glass | Size | Density => {
                    Some(copy.style)
                }
                Create | Refresh | Restore | Delete => Some(copy.backup),
                Destination | Preview | Scan => Some(copy.data_path),
                Bundle | Import | ImportPolicy => {
                    Some(crate::transfer::bundle::Words::for_tag(tag).title)
                }
                _ => None,
            };
            let option = options.iter().position(|s| matches(s));
            if category
                || matches(title)
                || matches(detail)
                || option.is_some()
                || group.is_some_and(matches)
            {
                hits.push(Hit {
                    item,
                    route,
                    title,
                    detail: option.map_or(detail, |i| options[i]),
                    option,
                    prerequisite,
                });
            }
        };
        match route.location {
            Location::General => {
                let w = super::Words::for_tag(tag);
                add(
                    Language,
                    w.language,
                    text.language_hint,
                    &[w.en, w.zh, w.zh_tw, w.ja, w.fr, w.de, w.es],
                );
                add(AutoSave, w.auto_save, text.auto_hint, &[]);
                let platform = crate::system::Words::for_tag(tag);
                let updates = crate::updates::Words::for_tag(tag);
                add(
                    Version,
                    platform.version,
                    platform.platform,
                    &[updates.installed],
                );
                add(Licenses, updates.licenses, updates.read_licenses, &[]);
                add(
                    Channel,
                    updates.channel,
                    updates.ready,
                    &[updates.stable, updates.preview],
                );
                add(Check, updates.check, updates.ready, &updates.actions());
                add(Launch, w.launch, w.launch_hint, &[]);
                add(Minimized, w.minimized, text.minimized_hint, &[]);
                let w = platform;
                add(
                    Close,
                    w.close,
                    text.close_hint,
                    &[w.ask, w.minimize, w.exit],
                );
                add(Login, w.login, w.login_hint, &[w.on, w.off]);
                let window = crate::window::Words::for_tag(tag);
                let (maximize, fullscreen) = window.mode_labels(window_mode);
                for (item, title) in [
                    (WindowMin, window.minimize),
                    (WindowMax, maximize),
                    (Fullscreen, fullscreen),
                    (WindowClose, window.close),
                ] {
                    add(item, title, text.window_hint, &[text.window_title]);
                }
                add(Quit, copy.quit_label, text.quit_hint, &[]);
                add(SystemRefresh, w.refresh, copy.system, &[]);
                add(Notifications, w.notifications, text.notify_hint, &[w.test]);
                add(Cache, w.cache, text.cache_hint, &[w.clear]);
                for (item, title) in [
                    (DataFolder, w.data),
                    (Database, w.database),
                    (MediaFolder, w.media),
                    (RulesFolder, w.rule),
                    (BackupsFolder, w.backup),
                    (Logs, w.log),
                ] {
                    add(
                        item,
                        title,
                        w.paths,
                        &[
                            text.path_list_hint,
                            if item == Database { w.reveal } else { w.open },
                        ],
                    );
                }
            }
            Location::Appearance => {
                let w = super::Words::for_tag(tag);
                add(
                    Zoom,
                    w.window_zoom,
                    text.zoom_hint,
                    &super::ZOOM_LEVELS.map(|(_, label)| label),
                );
                add(Contrast, w.window_contrast, text.contrast_hint, &[]);
                add(
                    Family,
                    w.family,
                    text.family_hint,
                    &[w.native_glass, w.prompt_hub, w.catppuccin, w.claude],
                );
                add(Mode, w.mode, text.mode_hint, &[w.system, w.light, w.dark]);
                add(
                    Variant,
                    w.variant,
                    text.variant_hint,
                    &[w.frappe, w.macchiato, w.mocha],
                );
                add(Accent, w.accent, text.accent_hint, &w.accents());
                add(
                    Backdrop,
                    w.backdrop,
                    w.backdrop_hint,
                    &[
                        w.backdrop_acrylic,
                        w.backdrop_mica,
                        w.backdrop_mica_alt,
                        w.backdrop_solid,
                    ],
                );
                add(Glass, w.native_glass, w.fluent_hint, &[text.glass_hint]);
                add(
                    Size,
                    w.size,
                    text.size_hint,
                    &[w.small, w.normal, w.large, w.extra_large],
                );
                add(
                    Density,
                    w.density,
                    text.spacing_hint,
                    &[w.compact, w.standard, w.comfortable],
                );
                add(Fonts, w.fonts, w.font_hint, &[w.replace]);
                add(AddFont, w.add, w.fonts, &[]);
                add(FontSearch, w.search, w.search_label, &[]);
                add(Earlier, w.earlier, w.fonts, &[]);
                add(Later, w.later, w.fonts, &[]);
                add(RemoveFont, w.remove, w.fonts, &[]);
                add(ResetFonts, w.reset, w.fonts, &[]);
            }
            Location::Security => {
                let w = crate::privacy::Words::for_tag(tag);
                add(Setup, w.setup, w.length, &[]);
                add(Unlock, w.unlock, w.metadata, &[]);
                add(Lock, w.lock, w.metadata, &[]);
                add(Change, w.change, w.length, &[]);
                add(Current, w.current, w.unlock, &[]);
                add(Password, w.new_password, w.length, &[]);
                add(Confirm, w.confirm, w.length, &[]);
            }
            Location::DataBackups => {
                let b = crate::transfer::bundle::Words::for_tag(tag);
                let w = crate::transfer::TransferText::for_tag(tag);
                add(Bundle, b.title, b.hint, &[b.export]);
                add(Import, b.choose, b.hint, &[]);
                add(
                    ImportPolicy,
                    b.policy,
                    b.need_preview,
                    &[
                        b.skip,
                        b.duplicate,
                        b.replace,
                        b.skip_hint,
                        b.duplicate_hint,
                        b.replace_hint,
                    ],
                );
                add(Provider, w.provider, w.replacement, &["WebDAV", "S3"]);
                for (item, title) in [
                    (Endpoint, w.endpoint),
                    (Username, w.username),
                    (Secret, w.password),
                    (Region, w.region),
                    (Bucket, w.bucket),
                    (AccessKey, w.access_key),
                    (SecretKey, w.secret_key),
                    (Test, w.test),
                    (Save, w.save),
                ] {
                    add(item, title, w.provider, &[]);
                }
                add(Zip, w.export_title, w.export_hint, &[w.export]);
                for (item, title) in [(Data, w.data), (Media, w.media), (Rule, w.rule)] {
                    add(item, title, w.export_title, &[]);
                }
                let w = crate::maintenance::Words::for_tag(tag);
                add(Create, w.create, w.backup_hint, &[]);
                add(Refresh, w.refresh, copy.backup, &[]);
                add(Restore, w.restore, w.replace_note, &[]);
                add(Delete, w.delete, w.delete_note, &[]);
                add(Destination, w.destination, w.path_hint, &[w.active, w.next]);
                add(
                    Preview,
                    w.preview,
                    w.path_hint,
                    &[
                        w.migrate,
                        w.switch_to,
                        w.review_overwrite,
                        w.overwrite,
                        w.copy_note,
                        w.switch_note,
                        w.overwrite_note,
                    ],
                );
                add(Scan, w.scan, w.preview_recovery, &[w.recover]);
            }
            Location::Commands => {
                let w = crate::shortcuts::words::Words::for_tag(tag);
                add(
                    Action,
                    w.action,
                    text.action_hint,
                    &[w.show, w.new_prompt, w.dashboard, w.title],
                );
                add(Scope, w.scope, w.hint, &[w.local, w.global]);
                add(Keys, w.accelerator, text.key_hint, &[w.add]);
                add(Active, w.active, w.title, &[w.edit, w.remove]);
            }
            Location::Library | Location::Dashboard => unreachable!(),
        }
    }
    hits.sort_by_key(|hit| !matches(hit.title));
    hits
}
