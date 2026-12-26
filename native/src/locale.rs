use std::fmt::Write;
use std::sync::LazyLock;

struct Catalog {
    tag: &'static str,
    #[cfg(test)]
    source: &'static str,
    text: LazyLock<LibraryText>,
}

macro_rules! catalog {
    ($tag:literal) => {{
        const SOURCE: &str = include_str!(concat!("../locales/library/", $tag, ".txt"));
        Catalog {
            tag: $tag,
            #[cfg(test)]
            source: SOURCE,
            text: LazyLock::new(|| {
                LibraryText::parse(SOURCE.lines())
                    .unwrap_or_else(|key| panic!("Invalid library catalog for {}: {key}", $tag))
            }),
        }
    }};
}

static CATALOGS: [Catalog; 7] = [
    catalog!("en"),
    catalog!("zh"),
    catalog!("zh-TW"),
    catalog!("ja"),
    catalog!("de"),
    catalog!("es"),
    catalog!("fr"),
];

// The same schema defines the host's typed fields and all required translation keys.
macro_rules! library_text {
    ($($key:ident),+ $(,)?) => {
        #[derive(Debug)]
        pub struct LibraryText {
            $(pub $key: &'static str,)+
        }

        impl LibraryText {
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
                if !valid_range(text.range) {
                    return Err("range");
                }
                Ok(text)
            }
        }
    };
}

library_text!(
    library,
    loading,
    empty,
    failed,
    refresh,
    refreshed,
    quit,
    refresh_label,
    quit_label,
    titles,
    locked,
    retry,
    selected,
    range,
);

fn valid_range(template: &str) -> bool {
    // Three distinct tokens account for all six braces, in any language's order.
    template.matches(['{', '}']).count() == 6
        && ["{first}", "{last}", "{total}"]
            .iter()
            .all(|token| template.contains(token))
}

impl LibraryText {
    pub fn for_tag(tag: &str) -> &'static Self {
        let mut parts = tag.split(['-', '_']);
        let language = parts.next().unwrap_or_default();
        let requested = if language.eq_ignore_ascii_case("zh")
            && parts.any(|p| p.eq_ignore_ascii_case("Hant") || p.eq_ignore_ascii_case("TW"))
        {
            "zh-TW"
        } else {
            language
        };
        &CATALOGS
            .iter()
            .find(|catalog| catalog.tag.eq_ignore_ascii_case(requested))
            .unwrap_or(&CATALOGS[0])
            .text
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
        for catalog in &CATALOGS {
            for (key, blank) in [
                ("refresh", "refresh="),
                ("refresh_label", "refresh_label= \t\u{3000}"),
            ] {
                let deleted = catalog
                    .source
                    .lines()
                    .filter(|line| line.split_once('=').unwrap().0 != key);
                for replacement in [None, Some(blank)] {
                    let changed = deleted.clone().chain(replacement);
                    let error = LibraryText::parse(changed).unwrap_err();
                    assert_eq!(error, key, "{}", catalog.tag);
                }
            }
        }
    }

    #[test]
    fn range_requires_exactly_one_of_each_named_placeholder() {
        for catalog in &CATALOGS {
            let without_range = catalog
                .source
                .lines()
                .filter(|line| !line.starts_with("range="));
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
                assert_eq!(error, "range", "{}: {invalid}", catalog.tag);
            }
        }
    }

    #[test]
    fn english_probe_can_identify_library_states_and_actions() {
        let text = LibraryText::for_tag("en");
        assert_eq!(text.empty, "No prompts yet");
        assert_eq!(text.failed, "Could not open library");
        assert_eq!(text.refreshed, "Library refreshed");
        assert_eq!(text.refresh_label, "Refresh library");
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
