use super::{media_references, AppError, PromptBundleManifest};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

// Interpret both separator styles on every host. In particular, a drive,
// alternate data stream or DOS device must not become a normal ZIP member.
pub(super) fn safe_relative_path(raw: &str) -> Result<PathBuf, AppError> {
    let mut path = PathBuf::new();
    for part in raw.split(['/', '\\']) {
        let stem = part.split('.').next().unwrap_or_default().trim_end();
        let device = stem.to_ascii_uppercase();
        if part.is_empty()
            || part.ends_with(['.', ' '])
            || part.contains([':', '<', '>', '"', '|', '?', '*'])
            || part.chars().any(char::is_control)
            || matches!(
                device.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            )
            || device
                .strip_prefix("COM")
                .or_else(|| device.strip_prefix("LPT"))
                .is_some_and(|n| {
                    matches!(
                        n,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
        {
            return Err(AppError::validation("unsafe bundle media path"));
        }
        path.push(part);
    }
    Ok(path)
}

/// Reject links, junctions and non-directory ancestors before touching a path.
pub(super) fn check_media_path(root: &Path, relative: &Path) -> Result<(), AppError> {
    let mut path = root.to_owned();
    let mut parts = relative.components();
    loop {
        let next = parts.next();
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(AppError::io(format!("failed to inspect media path: {e}"))),
        };
        #[cfg(windows)]
        let link = {
            use std::os::windows::fs::MetadataExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
            metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        };
        #[cfg(not(windows))]
        let link = metadata.is_symlink();
        if link {
            return Err(AppError::validation("bundle media path crosses a link"));
        }
        match next {
            Some(part) if metadata.is_dir() => path.push(part),
            None if metadata.is_file() => return Ok(()),
            _ => {
                return Err(AppError::io(
                    "bundle media path collides with an existing entry",
                ))
            }
        }
    }
}

/// Old bundles stored a bare image at media/name. Keep that original path
/// and make the same staged payload available to the desktop media reader.
pub(super) fn media_aliases(
    manifest: &PromptBundleManifest,
    media: &[(PathBuf, Vec<u8>)],
) -> Result<Vec<(usize, PathBuf)>, AppError> {
    let paths: HashMap<_, _> = media
        .iter()
        .enumerate()
        .map(|(i, (path, _))| (path.as_path(), i))
        .collect();
    let mut used = HashSet::new();
    let mut aliases = HashSet::new();
    for (kind, name) in media_references(&manifest.prompts, &manifest.revisions) {
        let relative = safe_relative_path(name)?;
        let bare = relative.file_name() == Some(relative.as_os_str());
        if bare {
            let managed = Path::new(kind).join(&relative);
            if let Some(&index) = paths.get(managed.as_path()) {
                used.insert(index);
                continue;
            }
            if let Some(&index) = paths.get(relative.as_path()) {
                aliases.insert((index, managed));
            }
        }
        let index = paths
            .get(relative.as_path())
            .ok_or_else(|| AppError::validation("bundle references missing media"))?;
        used.insert(*index);
    }
    if used.len() != media.len() {
        return Err(AppError::validation("bundle contains unreferenced media"));
    }
    Ok(aliases.into_iter().collect())
}
