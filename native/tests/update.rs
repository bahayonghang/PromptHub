use prompthub_native::update::{Failure, Updater};

#[test]
fn unmanaged_build_has_no_check_or_install_capability() {
    assert!(matches!(Updater::installed(), Err(Failure::Unavailable)));
}
