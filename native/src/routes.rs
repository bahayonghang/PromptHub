//! Only destinations with a live view belong in navigation or keyboard routing.
use crate::locale::LibraryText;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    Refresh,
    Quit,
}

pub struct Destination {
    pub id: &'static str,
    pub settings_section: Option<&'static str>,
    pub title: fn(&LibraryText) -> &'static str,
    pub initial_action: FocusTarget,
}

pub const LIBRARY: Destination = Destination {
    id: "library",
    settings_section: None,
    title: |copy| copy.library,
    initial_action: FocusTarget::Refresh,
};

pub const DESTINATIONS: &[Destination] = &[LIBRARY];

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
        assert!(resolve("settings", Some("backup")).is_none());
    }
}
