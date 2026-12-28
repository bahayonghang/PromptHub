crate::catalog!(LaunchText, "launch", temporary, empty);

#[test]
fn temporary_guidance_keeps_both_commands_in_every_language() {
    for language in prompthub_native::locale::LANGUAGES {
        let copy = LaunchText::for_tag(language);
        assert!(copy.temporary.contains("just dev-live"), "{language}");
        assert!(copy.empty.contains("just dev"), "{language}");
    }
}
