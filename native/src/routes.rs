//! Only destinations with a live view belong in navigation or keyboard routing.
use crate::locale::LibraryText;
use nsh_core::{
    element::KeyOptions,
    keymap::{OverFocused, When},
};

/// Route the top modal's commands even when a native text field has focus.
/// Remove the bindings during composition so Escape stays with the IME.
pub fn modal_keys() -> KeyOptions {
    KeyOptions {
        when: When::Always,
        over_focused: OverFocused::Always,
        ..Default::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    Refresh,
    Back,
    Quit,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Location {
    Library,
    Dashboard,
    General,
    Appearance,
    Security,
    Storage,
    Backup,
    DataPath,
    Shortcuts,
}

pub struct Destination {
    pub location: Location,
    pub id: &'static str,
    pub settings_section: Option<&'static str>,
    pub title: fn(&LibraryText) -> &'static str,
    pub initial_action: FocusTarget,
}

pub const LIBRARY: Destination = Destination {
    location: Location::Library,
    id: "library",
    settings_section: None,
    title: |copy| copy.library,
    initial_action: FocusTarget::Refresh,
};

pub const DASHBOARD: Destination = Destination {
    location: Location::Dashboard,
    id: "dashboard",
    settings_section: None,
    title: |copy| copy.dashboard,
    initial_action: FocusTarget::Back,
};

const fn section(
    location: Location,
    name: &'static str,
    title: fn(&LibraryText) -> &'static str,
) -> Destination {
    Destination {
        location,
        id: "settings",
        settings_section: Some(name),
        title,
        initial_action: FocusTarget::Back,
    }
}

pub const DESTINATIONS: &[Destination] = &[
    LIBRARY,
    DASHBOARD,
    section(Location::General, "general", |copy| copy.general),
    section(Location::Appearance, "appearance", |copy| copy.appearance),
    section(Location::Security, "security", |copy| copy.security),
    section(Location::Storage, "storage", |copy| copy.storage),
    section(Location::Backup, "backup", |copy| copy.backup),
    section(Location::DataPath, "dataPath", |copy| copy.data_path),
    section(Location::Shortcuts, "shortcuts", |copy| copy.shortcuts),
];

pub fn resolve(id: &str, section: Option<&str>) -> Option<&'static Destination> {
    DESTINATIONS
        .iter()
        .find(|item| item.id == id && item.settings_section == section)
}

impl Destination {
    pub fn first_action(&self, available: bool) -> FocusTarget {
        if available {
            self.initial_action
        } else {
            FocusTarget::Quit
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mounted_destinations_can_receive_keyboard_focus() {
        let route = resolve("library", None).unwrap();
        assert_eq!(route.first_action(false), FocusTarget::Quit);
        assert_eq!(route.first_action(true), FocusTarget::Refresh);
        assert!(resolve("library", Some("general")).is_none());
        assert!(resolve("settings", None).is_none());
        assert!(resolve("settings", Some("about")).is_none());
    }

    #[test]
    fn dashboard_is_a_localized_library_peer_with_a_way_back() {
        let route = resolve("dashboard", None).expect("activity is reachable from the rail");
        assert_eq!(route.first_action(true), FocusTarget::Back);
        assert_eq!((route.title)(LibraryText::for_tag("zh")), "仪表盘");
        assert!(resolve("settings", Some("dashboard")).is_none());
    }

    #[test]
    fn every_mounted_settings_section_has_one_localized_destination() {
        let sections = [
            "general",
            "appearance",
            "security",
            "storage",
            "backup",
            "dataPath",
            "shortcuts",
        ];
        assert!(
            DESTINATIONS
                .iter()
                .filter_map(|d| d.settings_section)
                .eq(sections)
        );
        assert!(resolve("settings", Some("system")).is_none());
        assert!(resolve("settings", Some("updates")).is_none());
        for section in sections {
            let route = resolve("settings", Some(section)).expect(section);
            assert_eq!(
                DESTINATIONS
                    .iter()
                    .filter(|item| item.settings_section == Some(section))
                    .count(),
                1
            );
            let title = (route.title)(LibraryText::for_tag("zh-TW"));
            assert_ne!(title, (route.title)(LibraryText::for_tag("en")));
            assert_ne!(title, LibraryText::for_tag("zh-TW").library);
        }
    }
}
