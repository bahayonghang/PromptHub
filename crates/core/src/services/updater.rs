//! Platform labels and version parsing for native updates. The desktop owns
//! signed manifests, transport, progress and activation (Requirement 24).

use std::time::Duration;

use crate::error::AppError;

/// Deadline for an update check (24.2).
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

/// Platform label used in update settings (24.6).
pub fn get_platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Linux"
    }
}

/// Parse a release version, accepting a leading `v` or `V` (24.2). Signed
/// manifests additionally require the canonical form and validate the channel.
pub fn parse_version(raw: &str) -> Result<semver::Version, AppError> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    semver::Version::parse(stripped)
        .map_err(|e| AppError::validation(format!("invalid version `{raw}`: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_version_strips_leading_v_prefix() {
        assert_eq!(
            parse_version("v1.2.3").unwrap(),
            parse_version("1.2.3").unwrap()
        );
        assert_eq!(
            parse_version("V1.2.3").unwrap(),
            parse_version("1.2.3").unwrap()
        );
    }

    #[test]
    fn parse_version_trims_whitespace() {
        assert_eq!(
            parse_version("  1.2.3  ").unwrap(),
            parse_version("1.2.3").unwrap()
        );
    }

    #[test]
    fn parse_version_rejects_malformed_input() {
        assert_eq!(
            parse_version("not-a-version").unwrap_err().code_str(),
            "VALIDATION"
        );
        assert_eq!(parse_version("1.2").unwrap_err().code_str(), "VALIDATION");
        assert_eq!(parse_version("").unwrap_err().code_str(), "VALIDATION");
    }
}
