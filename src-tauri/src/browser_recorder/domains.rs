//! The sites a recording may act on: what the person confirmed, checked before it reaches the plugin.

use crate::error::{AppError, AppResult};

/// Most sites one recording may list.
const MAX_DOMAINS: usize = 10;

/// The host of `url` as the first suggestion for the list of sites (`https://a.example.com/x` gives
/// `a.example.com`); `None` when `url` is not a web address with a host.
pub fn suggested_domain(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    parsed.host_str().map(str::to_lowercase)
}

fn is_site(entry: &str) -> bool {
    let name = entry.strip_prefix("*.").unwrap_or(entry);
    let labels: Vec<&str> = name.split('.').collect();
    labels.len() >= 2
        && entry.len() <= 253
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn covers(entry: &str, host: &str) -> bool {
    match entry.strip_prefix("*.") {
        Some(suffix) => {
            host.len() > suffix.len()
                && host.ends_with(suffix)
                && host.as_bytes()[host.len() - suffix.len() - 1] == b'.'
        }
        None => entry == host,
    }
}

/// The list of sites to give the plugin: lower case, no repeats, each one a name such as
/// `tugas.example.com` or `*.example.com` (never a comma, a space or a path, which the plugin would
/// read as something else), and, when `url` is given, covering the host of `url`. An empty list is the
/// host of `url`.
///
/// # Errors
/// `InvalidInput` for an address that is not an http(s) address, a site that is not a name, too many
/// sites, or a list that does not cover the address.
pub fn normalize_domains(url: &str, entries: &[String]) -> AppResult<Vec<String>> {
    let host = if url.trim().is_empty() {
        None
    } else {
        Some(suggested_domain(url).ok_or_else(|| {
            AppError::InvalidInput("the address must be an http:// or https:// address of a site".into())
        })?)
    };
    let mut domains: Vec<String> = Vec::new();
    for entry in entries.iter().map(|entry| entry.trim().to_lowercase()).filter(|entry| !entry.is_empty()) {
        if !is_site(&entry) {
            return Err(AppError::InvalidInput(format!(
                "{entry} is not a site name (use tugas.example.com or *.example.com)"
            )));
        }
        if !domains.contains(&entry) {
            domains.push(entry);
        }
    }
    if domains.is_empty() {
        domains.extend(host.clone());
    }
    if domains.is_empty() {
        return Err(AppError::InvalidInput("give at least one site".into()));
    }
    if domains.len() > MAX_DOMAINS {
        return Err(AppError::InvalidInput(format!("a recording may act on at most {MAX_DOMAINS} sites")));
    }
    if let Some(host) = host {
        if !domains.iter().any(|entry| covers(entry, &host)) {
            return Err(AppError::InvalidInput(format!(
                "the sites must include {host}, the site the recording starts on"
            )));
        }
    }
    Ok(domains)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|entry| (*entry).to_owned()).collect()
    }

    #[test]
    fn no_entries_means_the_host_of_the_address() {
        assert_eq!(
            normalize_domains("https://Tugas.Example.com/board?x=1", &[]).unwrap(),
            list(&["tugas.example.com"])
        );
    }

    #[test]
    fn entries_are_lower_cased_and_not_repeated() {
        let domains = normalize_domains(
            "https://a.example.com/",
            &list(&["A.Example.com", " a.example.com ", "*.cdn.example.net"]),
        )
        .unwrap();
        assert_eq!(domains, list(&["a.example.com", "*.cdn.example.net"]));
    }

    #[test]
    fn a_wildcard_covers_its_subdomains_but_not_the_bare_name() {
        assert!(normalize_domains("https://tugas.example.com/", &list(&["*.example.com"])).is_ok());
        assert!(normalize_domains("https://example.com/", &list(&["*.example.com"])).is_err());
        assert!(normalize_domains("https://notexample.com/", &list(&["*.example.com"])).is_err());
    }

    #[test]
    fn the_list_must_cover_the_start_address() {
        let error =
            normalize_domains("https://tugas.example.com/", &list(&["other.example.com"])).unwrap_err().to_string();
        assert!(error.contains("tugas.example.com"), "{error}");
    }

    #[test]
    fn anything_that_is_not_a_site_name_is_refused() {
        for bad in [
            "a.example.com,b.example.com",
            "a.example.com/path",
            "a b.example.com",
            "https://a.example.com",
            "localhost",
            "-a.example.com",
            "a..example.com",
            "*",
            "*.com.*",
        ] {
            assert!(normalize_domains("", &list(&[bad])).is_err(), "{bad} must be refused");
        }
    }

    #[test]
    fn only_web_addresses_start_a_recording() {
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "not a url", "ftp://a.example.com"] {
            assert!(normalize_domains(bad, &[]).is_err(), "{bad} must be refused");
        }
    }

    #[test]
    fn too_many_sites_are_refused() {
        let many: Vec<String> = (0..11).map(|index| format!("s{index}.example.com")).collect();
        assert!(normalize_domains("", &many).is_err());
    }
}
