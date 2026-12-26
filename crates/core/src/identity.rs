//! The desktop and standalone helper must select the same release and user root.
pub const APPLICATION_ID: &str = "com.prompthub.desktop";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn matches(identifier: &str, version: &str) -> bool {
    identifier == APPLICATION_ID && version == VERSION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_a_different_library_or_release() {
        assert!(matches("com.prompthub.desktop", VERSION));
        assert!(!matches("com.prompthub.preview", VERSION));
        assert!(!matches(APPLICATION_ID, "0.0.0"));
    }
}
