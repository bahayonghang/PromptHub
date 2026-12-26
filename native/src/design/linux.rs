#[derive(Default)]
struct Portal<'a> {
    scheme: Option<u32>,
    contrast: Option<u32>,
    motion: Option<u32>,
    gnome_scheme: Option<&'a str>,
    gnome_contrast: Option<bool>,
    animations: Option<bool>,
    text_scale: Option<f64>,
}

impl Portal<'_> {
    fn dark(&self) -> Option<bool> {
        match self.scheme {
            Some(1) => Some(true),
            Some(2) => Some(false),
            _ => match self.gnome_scheme {
                Some("prefer-dark") => Some(true),
                Some("prefer-light") => Some(false),
                _ => None,
            },
        }
    }

    fn high_contrast(&self) -> bool {
        self.contrast == Some(1) || self.gnome_contrast == Some(true)
    }

    fn reduced_motion(&self) -> Option<bool> {
        // Zero means "no preference", not "force animations on".
        if self.motion == Some(1) {
            Some(true)
        } else {
            self.animations.map(|enabled| !enabled)
        }
    }

    fn scale(&self) -> Option<f32> {
        self.text_scale
            .map(|scale| scale as f32)
            .filter(|scale| scale.is_finite() && *scale > 0.)
    }
}

#[cfg(target_os = "linux")]
pub(super) fn system_appearance() -> nsh_core::prelude::Signal<super::SystemAppearance> {
    use ashpd::desktop::settings::{
        APPEARANCE_NAMESPACE, COLOR_SCHEME_KEY, CONTRAST_KEY, REDUCED_MOTION_KEY, Settings,
    };
    use futures_lite::StreamExt;
    use nsh_core::prelude::*;

    const INTERFACE: &str = "org.gnome.desktop.interface";
    const ACCESS: &str = "org.gnome.desktop.a11y.interface";
    const NAMESPACES: [&str; 3] = [APPEARANCE_NAMESPACE, INTERFACE, ACCESS];

    let current = signal(super::SystemAppearance::default());
    spawn(async move {
        let Ok(settings) = Settings::new().await else {
            return;
        };
        // Subscribe before the snapshot so a toggle during ReadAll isn't lost.
        let changes = settings.receive_setting_changed().await;
        let refresh = async || {
            let Ok(snapshot) = settings.read_all(&NAMESPACES).await else {
                return;
            };
            let get = |namespace: &str, key: &str| snapshot.get(namespace)?.get(key);
            let standard = |key| get(APPEARANCE_NAMESPACE, key)?.downcast_ref::<u32>().ok();
            let portal = Portal {
                scheme: standard(COLOR_SCHEME_KEY),
                contrast: standard(CONTRAST_KEY),
                motion: standard(REDUCED_MOTION_KEY),
                gnome_scheme: get(INTERFACE, "color-scheme").and_then(|v| v.downcast_ref().ok()),
                gnome_contrast: get(ACCESS, "high-contrast").and_then(|v| v.downcast_ref().ok()),
                animations: get(INTERFACE, "enable-animations").and_then(|v| v.downcast_ref().ok()),
                text_scale: get(INTERFACE, "text-scaling-factor")
                    .and_then(|v| v.downcast_ref().ok()),
            };
            current.set(super::SystemAppearance::desktop(
                portal.dark(),
                portal.high_contrast(),
                portal.reduced_motion(),
                portal.scale(),
            ));
        };
        refresh().await;
        if let Ok(changes) = changes {
            let mut changes = std::pin::pin!(changes);
            while let Some(change) = changes.next().await {
                if NAMESPACES.contains(&change.namespace()) {
                    refresh().await;
                }
            }
        }
    });
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preference_changes_release_overrides_without_losing_desktop_accessibility() {
        let mut portal = Portal {
            scheme: Some(1),
            contrast: Some(1),
            motion: Some(1),
            animations: Some(true),
            text_scale: Some(1.5),
            ..Portal::default()
        };
        assert_eq!(portal.dark(), Some(true));
        assert!(portal.high_contrast());
        assert_eq!(portal.reduced_motion(), Some(true));
        assert_eq!(portal.scale(), Some(1.5));

        portal.scheme = Some(2);
        portal.contrast = Some(0);
        portal.motion = Some(0);
        portal.text_scale = Some(f64::NAN);
        assert_eq!(portal.dark(), Some(false));
        assert!(!portal.high_contrast());
        assert_eq!(portal.reduced_motion(), Some(false));
        assert_eq!(portal.scale(), None);

        portal.scheme = Some(0);
        portal.animations = Some(false);
        portal.gnome_contrast = Some(true);
        assert_eq!(portal.dark(), None);
        portal.gnome_scheme = Some("prefer-dark");
        assert_eq!(portal.dark(), Some(true));
        assert!(portal.high_contrast());
        assert_eq!(portal.reduced_motion(), Some(true));
        assert_eq!(Portal::default().reduced_motion(), None);
    }
}
