use std::fmt::Write;

use prompthub_core::error::{AppError, LibraryFailure};

pub const LANGUAGES: [&str; 7] = ["en", "zh", "zh-TW", "ja", "de", "es", "fr"];

pub fn normalize(tag: &str) -> &'static str {
    let mut parts = tag.split(['-', '_']);
    let language = parts.next().unwrap_or_default();
    if language.eq_ignore_ascii_case("zh")
        && parts.any(|p| p.eq_ignore_ascii_case("Hant") || p.eq_ignore_ascii_case("TW"))
    {
        return "zh-TW";
    }
    LANGUAGES
        .into_iter()
        .find(|code| code.eq_ignore_ascii_case(language))
        .unwrap_or("en")
}

/// Every surface declares its visible and accessible copy together. An unsupported
/// locale can fall back; a broken supported catalog must fail its own contract test.
#[macro_export]
macro_rules! catalog {
    ($name:ident, $folder:literal, $($key:ident $(=> $check:path)?),+ $(,)?) => {
        #[derive(Debug)]
        pub struct $name {
            $(pub $key: &'static str,)+
        }

        impl $name {
            const SOURCES: [&'static str; $crate::locale::LANGUAGES.len()] = [
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/locales/", $folder, "/en.txt")),
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/locales/", $folder, "/zh.txt")),
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/locales/", $folder, "/zh-TW.txt")),
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/locales/", $folder, "/ja.txt")),
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/locales/", $folder, "/de.txt")),
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/locales/", $folder, "/es.txt")),
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/locales/", $folder, "/fr.txt")),
            ];

            pub fn for_tag(tag: &str) -> &'static Self {
                use std::sync::OnceLock;
                use $crate::locale::{LANGUAGES, normalize};
                static CATALOGS: [OnceLock<$name>; LANGUAGES.len()] =
                    [const { OnceLock::new() }; LANGUAGES.len()];
                let code = normalize(tag);
                let index = LANGUAGES.iter().position(|&item| item == code).unwrap();
                CATALOGS[index].get_or_init(|| {
                    Self::parse(Self::SOURCES[index].lines())
                        .unwrap_or_else(|key| panic!("Invalid {}/{code}: {key}", $folder))
                })
            }
            fn parse(lines: impl Iterator<Item = &'static str>) -> Result<Self, &'static str> {
                $(let mut $key = None;)+
                for line in lines {
                    let (name, value) = line.split_once('=').ok_or(line)?;
                    let slot = match name {
                        $(stringify!($key) => &mut $key,)+
                        _ => return Err(name),
                    };
                    if value.trim().is_empty() || value == name || slot.replace(value).is_some() {
                        return Err(name);
                    }
                }
                let text = Self {
                    $($key: $key.ok_or(stringify!($key))?,)+
                };
                $($(if !$check(text.$key) {
                    return Err(stringify!($key));
                })?)+
                Ok(text)
            }
        }

        #[cfg(test)]
        #[test]
        fn complete_localized_surface_in_every_language() {
            for (tag, source) in $crate::locale::LANGUAGES.into_iter().zip($name::SOURCES) {
                let text = $name::for_tag(tag);
                $(assert!(!text.$key.trim().is_empty());)+
                for line in source.lines() {
                    let (key, _) = line.split_once('=').unwrap();
                    let missing = source.lines().filter(|&item| item != line);
                    assert_eq!($name::parse(missing).unwrap_err(), key, "{tag}");
                }
            }
        }
    };
}

catalog!(
    LibraryText, "library",
    library,
    dashboard,
    loading,
    empty,
    failed,
    invalid_pointer,
    unreadable_pointer,
    directory_unavailable,
    missing_database,
    foreign_database,
    corrupt_database,
    newer_database,
    database_access,
    owned,
    backup_directory_unavailable,
    backup_failed,
    endpoint_failed,
    refresh,
    refreshed,
    quit,
    refresh_label,
    quit_label,
    titles,
    locked,
    retry,
    selected,
    range => valid_range,
    settings,
    general,
    editing,
    startup,
    reading,
    style,
    appearance,
    security,
    data_backups,
    backup,
    data_path,
    system,
    commands,
    updates,
    folders,
    clear_folder,
    return_library,
    settings_label,
    navigation_width,
    resize_help,
    navigation_read_failed,
    navigation_save_failed,
);

fn valid_range(template: &str) -> bool {
    // Three distinct tokens account for all six braces, in any language's order.
    template.matches(['{', '}']).count() == 6
        && ["{first}", "{last}", "{total}"]
            .iter()
            .all(|token| template.contains(token))
}

impl LibraryText {
    /// The same string feeds the visible status and its live announcement.
    /// Diagnostics and structured details may contain private data.
    pub fn failure_message(&self, error: &AppError) -> String {
        let reason = match error.library_failure {
            Some(LibraryFailure::InvalidPointer) => self.invalid_pointer,
            Some(LibraryFailure::UnreadablePointer) => self.unreadable_pointer,
            Some(LibraryFailure::DirectoryUnavailable) => self.directory_unavailable,
            Some(LibraryFailure::MissingDatabase) => self.missing_database,
            Some(LibraryFailure::ForeignDatabase) => self.foreign_database,
            Some(LibraryFailure::CorruptDatabase) => self.corrupt_database,
            Some(LibraryFailure::NewerDatabase) => self.newer_database,
            Some(LibraryFailure::DatabaseAccess) => self.database_access,
            Some(LibraryFailure::Owned) => self.owned,
            Some(LibraryFailure::BackupDirectoryUnavailable) => self.backup_directory_unavailable,
            Some(LibraryFailure::Backup) => self.backup_failed,
            Some(LibraryFailure::Endpoint) => self.endpoint_failed,
            None => return format!("{} · {}", self.failed, error.code),
        };
        format!("{} · {reason} · {}", self.failed, error.code)
    }

    pub fn page_range(&self, first: u64, last: u64, total: u64) -> String {
        let mut result = String::with_capacity(self.range.len());
        let mut rest = self.range;
        while let Some((prefix, field)) = rest.split_once('{') {
            let (name, suffix) = field.split_once('}').expect("validated range");
            let number = match name {
                "first" => first,
                "last" => last,
                "total" => total,
                _ => unreachable!("validated range"),
            };
            write!(result, "{prefix}{number}").unwrap();
            rest = suffix;
        }
        result.push_str(rest);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalog_requires_visible_and_accessible_text_without_fallback() {
        for (tag, source) in LANGUAGES.into_iter().zip(LibraryText::SOURCES) {
            for (key, blank) in [
                ("refresh", "refresh="),
                ("refresh_label", "refresh_label= \t\u{3000}"),
                ("return_library", "return_library="),
                ("quit_label", "quit_label="),
            ] {
                let deleted = source
                    .lines()
                    .filter(|line| line.split_once('=').unwrap().0 != key);
                for replacement in [None, Some(blank)] {
                    let changed = deleted.clone().chain(replacement);
                    let error = LibraryText::parse(changed).unwrap_err();
                    assert_eq!(error, key, "{tag}");
                }
            }
        }
    }

    #[test]
    fn range_requires_exactly_one_of_each_named_placeholder() {
        for (tag, source) in LANGUAGES.into_iter().zip(LibraryText::SOURCES) {
            let without_range = source.lines().filter(|line| !line.starts_with("range="));
            for invalid in [
                "range={first} to {last}",
                "range={first} to {first} of {total}",
                "range={first} to {last} of {total} {total}",
                "range={first} to {last} of {count}",
                "range={first} to {last} of {{total}}",
                "range={first} to {last} of {total}}",
                "range={first} to {last} of {total",
            ] {
                let changed = without_range.clone().chain([invalid]);
                let error = LibraryText::parse(changed).unwrap_err();
                assert_eq!(error, "range", "{tag}: {invalid}");
            }
        }
    }

    #[test]
    fn unrelated_failures_never_show_or_infer_a_cause_from_diagnostics() {
        let error = AppError::validation("PromptHub database is missing: private-location")
            .with_details(serde_json::json!({"reason":"MissingDatabase"}));
        for tag in LANGUAGES {
            let text = LibraryText::for_tag(tag);
            assert_eq!(
                text.failure_message(&error),
                format!("{} · VALIDATION", text.failed)
            );
        }
    }

    #[test]
    fn english_probe_can_identify_library_states_and_actions() {
        let text = LibraryText::for_tag("en");
        assert_eq!(text.empty, "No prompts yet");
        assert_eq!(text.failed, "Could not open library");
        assert_eq!(text.refreshed, "Library refreshed");
        assert_eq!(text.refresh_label, "Refresh library");
        assert_eq!(text.return_library, "Back to library");
        assert_eq!(text.quit_label, "Quit PromptHub");
    }

    #[test]
    fn each_language_renders_the_page_in_its_own_word_order() {
        for (tag, expected) in [
            ("en", "21 to 40 of 73"),
            ("zh", "第 21 至 40 条，共 73 条"),
            ("zh-TW", "第 21 至 40 筆，共 73 筆"),
            ("ja", "全 73 件中 21～40 件"),
            ("de", "21 bis 40 von 73"),
            ("es", "Del 21 al 40 de 73"),
            ("fr", "De 21 à 40 sur 73"),
        ] {
            let text = LibraryText::for_tag(tag);
            assert_eq!(text.page_range(21, 40, 73), expected, "{tag}");
        }
    }

    #[test]
    fn library_actions_use_the_requested_language_or_english() {
        for (tag, refresh, label) in [
            ("en", "Refresh", "Refresh library"),
            ("zh", "刷新", "刷新提示词库"),
            ("zh-TW", "重新整理", "重新整理提示詞庫"),
            ("zh-Hant-HK", "重新整理", "重新整理提示詞庫"),
            ("ZH_tw", "重新整理", "重新整理提示詞庫"),
            ("zh-Hans-CN", "刷新", "刷新提示词库"),
            ("ja", "更新", "ライブラリを更新"),
            ("de", "Aktualisieren", "Bibliothek aktualisieren"),
            ("es", "Actualizar", "Actualizar la biblioteca"),
            ("fr-CA", "Actualiser", "Actualiser la bibliothèque"),
            ("fringe", "Refresh", "Refresh library"),
            ("it", "Refresh", "Refresh library"),
            ("", "Refresh", "Refresh library"),
        ] {
            let text = LibraryText::for_tag(tag);
            assert_eq!(
                (text.refresh, text.refresh_label),
                (refresh, label),
                "{tag}"
            );
        }
    }
}
