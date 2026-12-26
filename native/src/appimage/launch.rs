use std::path::Path;

pub(super) fn eligible(
    image: &Path,
    mount: &Path,
    desktop: &Path,
    data_override: bool,
    install_override: bool,
) -> bool {
    !data_override
        && !install_override
        && image.has_root()
        && mount.has_root()
        && !image.starts_with(mount)
        && desktop == mount.join("usr/bin/prompthub")
}

pub(super) fn matching_script(script: &str, release: &str) -> bool {
    script
        .lines()
        .filter(|line| line.starts_with("HELPER_VERSION"))
        .eq([release])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_embedded_string_or_second_assignment_does_not_identify_the_launcher() {
        let release = "HELPER_VERSION = \"1.0.0\"";
        assert!(matching_script(
            "import os\nHELPER_VERSION = \"1.0.0\"\n",
            release
        ));
        for script in [
            "HELPER_VERSION = \"1.0.1\"",
            "# HELPER_VERSION = \"1.0.0\"",
            "HELPER_VERSION = \"1.0.0\"\nHELPER_VERSION=\"1.0.1\"",
        ] {
            assert!(!matching_script(script, release));
        }
    }

    #[test]
    fn only_the_mounted_product_can_publish_outside_a_fixture() {
        let image = Path::new("/home/user/My PromptHub.AppImage");
        let mount = Path::new("/tmp/.mount_promptabc");
        let desktop = mount.join("usr/bin/prompthub");
        assert!(eligible(image, mount, &desktop, false, false));
        for (data, install) in [(true, false), (false, true), (true, true)] {
            assert!(!eligible(image, mount, &desktop, data, install));
        }
        for other in [
            Path::new("/usr/bin/prompthub"),
            Path::new("/tmp/.mount_promptabc/usr/bin/prompthub-helper"),
            Path::new("/tmp/.mount_promptabc/other/usr/bin/prompthub"),
        ] {
            assert!(!eligible(image, mount, other, false, false));
        }
        assert!(!eligible(
            &mount.join("image"),
            mount,
            &desktop,
            false,
            false
        ));
        assert!(!eligible(Path::new("image"), mount, &desktop, false, false));
    }
}
