//! Which `browser-automation` plugin versions can do what the app asks of them.
//!
//! The real pause (`record_pause`, `record_resume`) and the watchable test run (`open` with `headed` and
//! `highlight`) came with `0.1.0-experimental.4`. An older plugin answers `Unknown operation` or ignores
//! the options, so the app refuses to use them on it and says what to update instead.
//!
//! `plugins::catalog` compares versions without the number after `-experimental.`, which is the only part
//! that differs between the plugin's early builds, so the rule is kept here.

/// The first plugin version with a real pause and a watchable test run.
pub const MIN_VERSION: &str = "0.1.0-experimental.4";

/// Whether `version` is [`MIN_VERSION`] or newer. A text that is not a version never is.
pub fn is_supported(version: &str) -> bool {
    let version = version.trim().trim_start_matches('v');
    let (core, pre_release) = match version.split_once('-') {
        Some((core, pre_release)) => (core, Some(pre_release)),
        None => (version.split('+').next().unwrap_or(version), None),
    };
    let Some(core) = parse_core(core) else { return false };
    let minimum = (0, 1, 0);
    if core != minimum {
        return core > minimum;
    }
    // Same 0.1.0: a release is newer than any build before it; an `experimental.N` build needs N >= 4.
    let Some(pre_release) = pre_release else { return true };
    pre_release
        .strip_prefix("experimental.")
        .and_then(|number| number.split(['+', '.']).next())
        .and_then(|number| number.parse::<u64>().ok())
        .is_some_and(|number| number >= 4)
}

fn parse_core(core: &str) -> Option<(u64, u64, u64)> {
    let mut parts = core.split('.');
    let parsed = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    parts.next().is_none().then_some(parsed)
}

/// The sentence the person reads when the installed plugin is too old.
pub fn update_message(version: &str) -> String {
    format!("the browser-automation plugin {version} is too old for this: update it to {MIN_VERSION} or newer")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_number_decides_among_early_builds() {
        assert!(!is_supported("0.1.0-experimental.3"));
        assert!(is_supported("0.1.0-experimental.4"));
        assert!(is_supported("0.1.0-experimental.12"));
        assert!(!is_supported("0.1.0-experimental.2"));
    }

    #[test]
    fn a_release_or_a_later_version_is_enough() {
        assert!(is_supported("0.1.0"));
        assert!(is_supported("v0.1.1-experimental.1"));
        assert!(is_supported("0.2.0-beta.1"));
        assert!(is_supported("1.0.0"));
        assert!(!is_supported("0.0.9"));
    }

    #[test]
    fn a_text_that_is_not_a_version_is_never_enough() {
        for text in ["", "latest", "0.1", "0.1.0.1", "0.1.0-experimental", "0.1.0-experimental.x", "0.1.0-alpha.9"] {
            assert!(!is_supported(text), "{text}");
        }
    }
}
