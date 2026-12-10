//! HTTPS downloads of the catalog and plugin tarballs, with size caps and timeouts.
//!
//! Only public addresses are contacted (graphrt-http's egress rules): a host
//! that is, or resolves to, a loopback, private, link-local (cloud metadata)
//! or otherwise non-public address is refused, for the first request and for
//! every redirect. The check runs in the DNS resolver the connection uses, so a
//! name cannot pass the check and then connect somewhere else (DNS rebinding).
//!
//! The [`Downloader`] trait lets tests serve fixture files without a network.

use std::fmt;
use std::net::SocketAddr;
use std::sync::{Arc, Once};
use std::time::Duration;

use futures::future::BoxFuture;

use crate::error::{AppError, AppResult};

/// Most redirects followed (GitHub release assets redirect once or twice).
const MAX_REDIRECTS: usize = 5;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// Called with `(received_bytes, total_bytes)` while a download runs.
pub type ProgressCallback = Arc<dyn Fn(u64, Option<u64>) + Send + Sync>;

/// Fetches a URL into memory.
pub trait Downloader: Send + Sync + fmt::Debug {
    /// Downloads `url`, failing when the body exceeds `max_bytes` or the whole
    /// transfer takes longer than `timeout`. Callers have already checked
    /// that `url` is HTTPS ([`require_https`]).
    ///
    /// # Errors
    /// `NotFound` when the server answers 404 (the catalog falls back from v2 to v1
    /// on it); `InvalidInput` when the body is too large; `Internal` otherwise.
    fn fetch(
        &self,
        url: &str,
        max_bytes: u64,
        timeout: Duration,
        progress: Option<ProgressCallback>,
    ) -> BoxFuture<'_, AppResult<Vec<u8>>>;

    /// Sends `body` (JSON) to `url` with POST and reads the answer, with the same limits and
    /// errors as [`Downloader::fetch`]. Only the plugin search uses it; a downloader that
    /// cannot post answers an error.
    ///
    /// # Errors
    /// As [`Downloader::fetch`]; `Internal` when this downloader does not post.
    fn post_json(
        &self,
        url: &str,
        _body: Vec<u8>,
        _max_bytes: u64,
        _timeout: Duration,
    ) -> BoxFuture<'_, AppResult<Vec<u8>>> {
        let url = url.to_owned();
        Box::pin(async move { Err(AppError::Internal(format!("this downloader cannot post to {url}"))) })
    }
}

/// `InvalidInput` unless `url` is an `https://` URL whose host is not a
/// loopback, private or link-local name or address (`localhost`, `10.0.0.1`,
/// `169.254.169.254`). Names are checked again when they resolve.
pub fn require_https(url: &str) -> AppResult<()> {
    let parsed = reqwest::Url::parse(url).map_err(|error| AppError::InvalidInput(format!("bad URL {url}: {error}")))?;
    if parsed.scheme() != "https" || parsed.host_str().is_none() {
        return Err(AppError::InvalidInput(format!("plugin downloads must use https: {url}")));
    }
    egress_policy().check_url(&parsed).map_err(|error| {
        AppError::InvalidInput(format!("plugin downloads only go to public addresses: {url} ({error})"))
    })
}

/// graphrt-http's default rules: public addresses only.
fn egress_policy() -> graphrt_http::EgressPolicy {
    graphrt_http::EgressPolicy::default()
}

/// Looks a host name up (the system resolver in the app; a fixed answer in tests).
type Lookup = Arc<dyn Fn(String) -> BoxFuture<'static, std::io::Result<Vec<SocketAddr>>> + Send + Sync>;

fn system_lookup() -> Lookup {
    Arc::new(|host: String| Box::pin(async move { Ok(tokio::net::lookup_host((host.as_str(), 0)).await?.collect()) }))
}

/// Which addresses a download may connect to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Addresses {
    /// graphrt-http's egress rules: public addresses only.
    PublicOnly,
    /// Whatever the computer's DNS answers. Only for a source pinned in the app whose bytes are
    /// checked against a pinned checksum (the Node.js runtime): VPN and proxy apps in "fake IP"
    /// mode (198.18.0.0/15) and DNS filters answer every name with a non-public address, and
    /// refusing those made the runtime impossible to download on such computers.
    AsResolved,
    /// [`Addresses::AsResolved`] for the hosts in the list, [`Addresses::PublicOnly`] for every
    /// other host. For the official plugin catalog ([`OFFICIAL_CATALOG_HOSTS`]): its index is
    /// signed with a built-in key and every plugin, skill and detail file it lists is checked
    /// against the sha256 in that signed index, so a VPN or DNS filter answering GitHub's
    /// names with private addresses no longer stops plugin installs and updates.
    AsResolvedFor(&'static [&'static str]),
}

/// Hosts of the official plugin catalog: the `catalog` release and plugin releases on
/// github.com, and the hosts GitHub redirects release downloads to.
pub const OFFICIAL_CATALOG_HOSTS: &[&str] =
    &["github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com", "plugins.graphrt.com"];

/// The hosts a GitHub repository archive is served from (`for_github_archives`).
pub const GITHUB_ARCHIVE_HOSTS: &[&str] = &["github.com", "codeload.github.com"];

impl Addresses {
    /// The rule for one host name.
    fn for_host(self, host: &str) -> Addresses {
        match self {
            Addresses::AsResolvedFor(hosts) => {
                let host = host.trim_end_matches('.');
                if hosts.iter().any(|allowed| allowed.eq_ignore_ascii_case(host)) {
                    Addresses::AsResolved
                } else {
                    Addresses::PublicOnly
                }
            }
            other => other,
        }
    }
}

/// Resolves names with `lookup`; with [`Addresses::PublicOnly`] it refuses any
/// name with a non-public address among its records.
struct AddressResolver {
    lookup: Lookup,
    addresses: Addresses,
}

impl fmt::Debug for AddressResolver {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("AddressResolver").field("addresses", &self.addresses).finish_non_exhaustive()
    }
}

impl reqwest::dns::Resolve for AddressResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        let lookup = self.lookup.clone();
        let addresses = self.addresses.for_host(&host);
        Box::pin(async move {
            if addresses == Addresses::PublicOnly {
                egress_policy().check_host_name(&host)?;
            }
            let resolved = lookup(host.clone()).await?;
            let allowed = match addresses {
                Addresses::PublicOnly => public_addresses(&host, resolved)?,
                Addresses::AsResolved if resolved.is_empty() => {
                    return Err(format!("`{host}` did not resolve to any address").into());
                }
                Addresses::AsResolved => resolved,
                Addresses::AsResolvedFor(_) => {
                    return Err(format!("no address rule for `{host}`").into());
                }
            };
            Ok(Box::new(allowed.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// `resolved` when every address is public; an error naming `host` otherwise.
fn public_addresses(host: &str, resolved: Vec<SocketAddr>) -> Result<Vec<SocketAddr>, graphrt_http::EgressError> {
    if resolved.is_empty() {
        return Err(graphrt_http::EgressError::InvalidUrl(format!("`{host}` did not resolve to any address")));
    }
    let policy = egress_policy();
    for address in &resolved {
        policy.check_ip(address.ip())?;
    }
    Ok(resolved)
}

/// The real downloader: reqwest with rustls, HTTPS only (redirects included).
#[derive(Debug)]
pub struct HttpsDownloader {
    client: reqwest::Client,
}

impl HttpsDownloader {
    /// Downloads from other URLs (deploy tools, links people give): public addresses only, up to
    /// [`MAX_REDIRECTS`] https redirects to public addresses.
    ///
    /// # Errors
    /// `Internal` when the HTTP client cannot be built.
    pub fn new() -> AppResult<Self> {
        Self::build(Addresses::PublicOnly, system_lookup(), None)
    }

    /// Downloads from a source pinned in the app (the Node.js runtime from nodejs.org,
    /// checked against its pinned SHA-256 afterwards): any address the computer's DNS
    /// answers with, no redirects.
    ///
    /// # Errors
    /// `Internal` when the HTTP client cannot be built.
    pub fn for_pinned_source() -> AppResult<Self> {
        Self::build(Addresses::AsResolved, system_lookup(), None)
    }

    /// Downloads for the plugin service from the official catalog: any address the
    /// computer's DNS answers with for [`OFFICIAL_CATALOG_HOSTS`] (signed index, sha256-checked
    /// files), public addresses only for every other host; https redirects as [`Self::new`].
    ///
    /// # Errors
    /// `Internal` when the HTTP client cannot be built.
    pub fn for_official_catalog() -> AppResult<Self> {
        Self::build(Addresses::AsResolvedFor(OFFICIAL_CATALOG_HOSTS), system_lookup(), None)
    }

    /// Downloads of repository archives from GitHub (project import): public addresses only,
    /// and a redirect may only go to [`GITHUB_ARCHIVE_HOSTS`] (`github.com/<o>/<r>/archive/..`
    /// answers with one redirect to `codeload.github.com`), so a link can never lead the server
    /// to another site.
    ///
    /// # Errors
    /// `Internal` when the HTTP client cannot be built.
    pub fn for_github_archives() -> AppResult<Self> {
        Self::build(Addresses::PublicOnly, system_lookup(), Some(GITHUB_ARCHIVE_HOSTS))
    }

    fn build(addresses: Addresses, lookup: Lookup, redirect_hosts: Option<&'static [&'static str]>) -> AppResult<Self> {
        install_crypto_provider();
        let redirect_policy = match addresses {
            Addresses::PublicOnly | Addresses::AsResolvedFor(_) => reqwest::redirect::Policy::custom(move |attempt| {
                if attempt.previous().len() >= MAX_REDIRECTS {
                    return attempt.error("too many redirects");
                }
                if attempt.url().scheme() != "https" {
                    return attempt.error("redirect to a non-https URL");
                }
                if let Some(hosts) = redirect_hosts {
                    if !attempt
                        .url()
                        .host_str()
                        .is_some_and(|host| hosts.iter().any(|allowed| allowed.eq_ignore_ascii_case(host)))
                    {
                        return attempt.error("redirect to a host that is not GitHub");
                    }
                }
                if let Err(error) = egress_policy().check_url(attempt.url()) {
                    return attempt.error(format!("redirect to a non-public address: {error}"));
                }
                attempt.follow()
            }),
            Addresses::AsResolved => reqwest::redirect::Policy::none(),
        };
        let client = reqwest::Client::builder()
            .redirect(redirect_policy)
            .https_only(true)
            .dns_resolver(Arc::new(AddressResolver { lookup, addresses }))
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .user_agent(concat!("graphrt-desktop/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| AppError::Internal(format!("could not set up the download client: {error}")))?;
        Ok(Self { client })
    }

    async fn fetch_inner(&self, url: &str, max_bytes: u64, progress: Option<ProgressCallback>) -> AppResult<Vec<u8>> {
        require_https(url)?;
        let response = self.client.get(url).send().await.map_err(download_error)?;
        read_body(response, url, max_bytes, progress).await
    }

    async fn post_inner(&self, url: &str, body: Vec<u8>, max_bytes: u64) -> AppResult<Vec<u8>> {
        require_https(url)?;
        let response = self
            .client
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await
            .map_err(download_error)?;
        read_body(response, url, max_bytes, None).await
    }
}

fn download_error(error: reqwest::Error) -> AppError {
    AppError::Internal(format!("download failed: {}", describe_error(&error)))
}

/// The body of a successful answer, within `max_bytes`.
async fn read_body(
    mut response: reqwest::Response,
    url: &str,
    max_bytes: u64,
    progress: Option<ProgressCallback>,
) -> AppResult<Vec<u8>> {
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(AppError::NotFound(url.to_owned()));
    }
    if response.status().is_redirection() {
        return Err(AppError::Internal(format!(
            "download failed: {url} answered {} (redirects are not followed for this download)",
            response.status()
        )));
    }
    if !response.status().is_success() {
        return Err(AppError::Internal(format!("download failed: {url} answered {}", response.status())));
    }
    let total = response.content_length();
    if total.is_some_and(|length| length > max_bytes) {
        return Err(too_large(max_bytes));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(download_error)? {
        if u64::try_from(body.len().saturating_add(chunk.len())).unwrap_or(u64::MAX) > max_bytes {
            return Err(too_large(max_bytes));
        }
        body.extend_from_slice(&chunk);
        if let Some(callback) = &progress {
            callback(u64::try_from(body.len()).unwrap_or(u64::MAX), total);
        }
    }
    Ok(body)
}

impl Downloader for HttpsDownloader {
    fn fetch(
        &self,
        url: &str,
        max_bytes: u64,
        timeout: Duration,
        progress: Option<ProgressCallback>,
    ) -> BoxFuture<'_, AppResult<Vec<u8>>> {
        let url = url.to_owned();
        Box::pin(async move {
            tokio::time::timeout(timeout, self.fetch_inner(&url, max_bytes, progress))
                .await
                .map_err(|_| AppError::Internal(format!("download of {url} timed out")))?
        })
    }

    fn post_json(
        &self,
        url: &str,
        body: Vec<u8>,
        max_bytes: u64,
        timeout: Duration,
    ) -> BoxFuture<'_, AppResult<Vec<u8>>> {
        let url = url.to_owned();
        Box::pin(async move {
            tokio::time::timeout(timeout, self.post_inner(&url, body, max_bytes))
                .await
                .map_err(|_| AppError::Internal(format!("request to {url} timed out")))?
        })
    }
}

/// Serves downloads from a folder instead of the network, for an install with no internet
/// (Graphrt Studio, air-gapped). The folder mirrors what would be fetched: a download of
/// `https://<host>/<path>` is the file `<root>/<host>/<path>`, e.g. `<root>/github.com/Graphrt/
/// graphrt-plugins/releases/download/catalog/index.json` and `<root>/nodejs.org/dist/v22.0.0/
/// node-v22.0.0-linux-x64.tar.xz`. The files are copies of the originals, so the catalog's
/// signature and every pinned checksum still hold. Nothing here opens a socket.
#[derive(Debug, Clone)]
pub struct MirrorDownloader {
    root: std::path::PathBuf,
}

impl MirrorDownloader {
    pub fn new(root: impl Into<std::path::PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The file a download of `url` reads.
    ///
    /// # Errors
    /// `InvalidInput` when `url` is not an `https://` URL with a host, or its path has an empty,
    /// dot or backslash segment (a way out of the folder).
    fn file_of(&self, url: &str) -> AppResult<std::path::PathBuf> {
        let parsed =
            reqwest::Url::parse(url).map_err(|error| AppError::InvalidInput(format!("bad URL {url}: {error}")))?;
        let host = parsed.host_str().filter(|_| parsed.scheme() == "https");
        let Some(host) = host else {
            return Err(AppError::InvalidInput(format!("plugin downloads must use https: {url}")));
        };
        let mut path = self.root.join(host.to_ascii_lowercase());
        let mut any = false;
        for segment in parsed.path_segments().into_iter().flatten() {
            let unsafe_segment = segment.is_empty()
                || segment == "."
                || segment == ".."
                || segment.contains(['\\', ':', '\0'])
                || segment.contains('%');
            if unsafe_segment {
                return Err(AppError::InvalidInput(format!("not a mirror path: {url}")));
            }
            path.push(segment);
            any = true;
        }
        if !any {
            return Err(AppError::InvalidInput(format!("not a mirror path: {url}")));
        }
        Ok(path)
    }
}

impl Downloader for MirrorDownloader {
    fn fetch(
        &self,
        url: &str,
        max_bytes: u64,
        _timeout: Duration,
        progress: Option<ProgressCallback>,
    ) -> BoxFuture<'_, AppResult<Vec<u8>>> {
        let url = url.to_owned();
        Box::pin(async move {
            let path = self.file_of(&url)?;
            let read = tokio::task::spawn_blocking(move || -> AppResult<Vec<u8>> {
                let metadata = match std::fs::metadata(&path) {
                    Ok(metadata) if metadata.is_file() => metadata,
                    Ok(_) => return Err(AppError::NotFound(format!("{url} is not in the offline plugin mirror"))),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        return Err(AppError::NotFound(format!("{url} is not in the offline plugin mirror")))
                    }
                    Err(error) => {
                        return Err(AppError::Internal(format!("could not read the offline plugin mirror: {error}")))
                    }
                };
                if metadata.len() > max_bytes {
                    return Err(too_large(max_bytes));
                }
                let bytes = std::fs::read(&path).map_err(|error| {
                    AppError::Internal(format!("could not read the offline plugin mirror: {error}"))
                })?;
                if let Some(progress) = progress {
                    progress(bytes.len() as u64, Some(bytes.len() as u64));
                }
                Ok(bytes)
            })
            .await
            .map_err(|error| AppError::Internal(format!("the offline plugin mirror read stopped: {error}")))?;
            read
        })
    }
}

pub(crate) fn too_large(max_bytes: u64) -> AppError {
    const MIB: u64 = 1024 * 1024;
    let limit = if max_bytes >= MIB { format!("{} MB", max_bytes / MIB) } else { format!("{} KB", max_bytes / 1024) };
    AppError::InvalidInput(format!("the download is larger than the {limit} limit"))
}

/// `error` and every error under it (`error sending request for url (…): client error
/// (Connect): dns error: …`), so a failed download says why it failed. A cause whose text
/// the message already holds is skipped. A refused non-public address gets a hint: on a
/// person's computer that is almost always a VPN, proxy app or DNS filter.
pub fn describe_error(error: &(dyn std::error::Error + 'static)) -> String {
    let mut text = error.to_string();
    let mut blocked_address = false;
    let mut cause = Some(error);
    while let Some(current) = cause {
        if let Some(graphrt_http::EgressError::BlockedAddress(_)) = current.downcast_ref::<graphrt_http::EgressError>()
        {
            blocked_address = true;
        }
        if !std::ptr::addr_eq(current, error) {
            let part = current.to_string();
            if !part.is_empty() && !text.contains(&part) {
                text.push_str(": ");
                text.push_str(&part);
            }
        }
        cause = current.source();
    }
    if blocked_address {
        text.push_str(
            "; the network on this computer gave a private address for this site, which a VPN, proxy app or DNS filter usually does",
        );
    }
    text
}

/// Uses the `ring` rustls backend, like graphrt-http. Installing fails
/// harmlessly when the process already chose one. Every HTTP client of the app calls this
/// one function, so the backend is chosen in a single place.
pub(crate) fn install_crypto_provider() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // rustls 0.23.48 marks the ring provider deprecated because it has no post-quantum
        // key exchange. The graphrt crates install the same provider and a process can
        // hold only one, so the app stays on ring until graphrt moves to aws-lc-rs.
        #[allow(deprecated)]
        let _already_installed = rustls::crypto::ring::default_provider().install_default();
    });
}

#[cfg(test)]
mod tests {
    use reqwest::dns::Resolve;

    use super::*;

    fn address(text: &str) -> SocketAddr {
        SocketAddr::new(text.parse().unwrap(), 0)
    }

    #[test]
    fn downloads_to_private_or_loopback_addresses_are_refused() {
        for url in [
            "https://127.0.0.1/plugin.tgz",
            "https://[::1]/plugin.tgz",
            "https://10.0.0.5/catalog.json",
            "https://192.168.1.10/catalog.json",
            "https://169.254.169.254/latest/meta-data",
            "https://[::ffff:10.0.0.1]/x",
            "https://0.0.0.0/x",
        ] {
            let error = require_https(url).unwrap_err();
            assert!(error.to_string().contains("public addresses"), "{url}: {error}");
        }
        assert!(require_https("https://github.com/Graphrt/graphrt-plugins/releases/x.tgz").is_ok());
        assert!(require_https("http://github.com/x.tgz").is_err(), "https only");
    }

    #[test]
    fn a_name_with_any_non_public_record_is_refused() {
        assert!(public_addresses("cdn.test", vec![address("140.82.112.3")]).is_ok());
        assert!(public_addresses("cdn.test", vec![address("140.82.112.3"), address("10.0.0.1")]).is_err());
        assert!(public_addresses("cdn.test", vec![address("fd00::1")]).is_err());
        assert!(public_addresses("cdn.test", vec![]).is_err());
    }

    #[tokio::test]
    async fn the_resolver_refuses_a_name_that_resolves_to_loopback() {
        let name: reqwest::dns::Name = "localhost".parse().unwrap();
        let resolver = AddressResolver { lookup: system_lookup(), addresses: Addresses::PublicOnly };
        let resolved = resolver.resolve(name).await;
        assert!(resolved.is_err(), "localhost must not be reachable for downloads");
    }

    /// DNS the way a VPN or proxy app in "fake IP" mode (Clash, Surge, sing-box…) answers it.
    fn fixed_lookup(answer: SocketAddr) -> Lookup {
        Arc::new(move |_host: String| Box::pin(async move { Ok(vec![answer]) }))
    }

    const NODE_URL: &str = "https://nodejs.org/dist/v22.23.5/node-v22.23.5-darwin-arm64.tar.xz";

    #[tokio::test]
    async fn a_fake_ip_answer_is_refused_for_other_downloads_and_the_message_says_why() {
        let downloader =
            HttpsDownloader::build(Addresses::PublicOnly, fixed_lookup(address("198.18.0.7")), None).unwrap();
        let error = downloader.fetch(NODE_URL, 1024, Duration::from_secs(10), None).await.unwrap_err().to_string();
        assert!(error.contains("error sending request"), "{error}");
        assert!(error.contains("198.18.0.7 is not a public address"), "the cause is spelled out: {error}");
        assert!(error.contains("VPN, proxy app or DNS filter"), "with a hint: {error}");
    }

    #[tokio::test]
    async fn the_pinned_source_connects_to_whatever_address_dns_gives() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accepted = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            drop(socket);
        });
        let downloader =
            HttpsDownloader::build(Addresses::AsResolved, fixed_lookup(address("127.0.0.1")), None).unwrap();
        let url = format!("https://nodejs.org:{port}/dist/x.tar.xz");
        let error = downloader.fetch(&url, 1024, Duration::from_secs(10), None).await.unwrap_err().to_string();
        tokio::time::timeout(Duration::from_secs(5), accepted)
            .await
            .expect("the download connected to the address DNS answered with")
            .unwrap();
        assert!(!error.contains("not a public address"), "{error}");
        let detail = error.split("error sending request for url").nth(1).unwrap_or_default();
        assert!(detail.contains("): "), "the causes follow the reqwest message: {error}");
    }

    #[tokio::test]
    async fn the_official_catalog_hosts_accept_a_fake_ip_answer_and_other_hosts_do_not() {
        let resolver = AddressResolver {
            lookup: fixed_lookup(address("198.18.0.7")),
            addresses: Addresses::AsResolvedFor(OFFICIAL_CATALOG_HOSTS),
        };
        for host in
            ["github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com", "GitHub.com."]
        {
            let resolved: Vec<SocketAddr> = resolver.resolve(host.parse().unwrap()).await.unwrap().collect();
            assert_eq!(resolved, vec![address("198.18.0.7")], "{host}");
        }
        for host in ["evil.test", "github.com.evil.test", "raw.githubusercontent.com", "api.github.com"] {
            let error = resolver.resolve(host.parse().unwrap()).await.err().unwrap();
            assert!(error.to_string().contains("not a public address"), "{host}: {error}");
        }
    }

    #[tokio::test]
    async fn the_official_catalog_download_connects_to_the_address_dns_gives_for_github() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accepted = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            drop(socket);
        });
        let downloader = HttpsDownloader::build(
            Addresses::AsResolvedFor(OFFICIAL_CATALOG_HOSTS),
            fixed_lookup(address("127.0.0.1")),
            None,
        )
        .unwrap();
        let url = format!("https://github.com:{port}/Graphrt/graphrt-plugins/releases/download/catalog/index-v2.json");
        let error = downloader.fetch(&url, 1024, Duration::from_secs(10), None).await.unwrap_err().to_string();
        tokio::time::timeout(Duration::from_secs(5), accepted)
            .await
            .expect("the download connected to the address DNS answered with")
            .unwrap();
        assert!(!error.contains("not a public address"), "{error}");
    }

    #[tokio::test]
    async fn the_official_catalog_download_explains_a_refused_non_catalog_host() {
        let downloader = HttpsDownloader::build(
            Addresses::AsResolvedFor(OFFICIAL_CATALOG_HOSTS),
            fixed_lookup(address("198.18.0.7")),
            None,
        )
        .unwrap();
        let error = downloader
            .fetch("https://cdn.example.com/plugin.tgz", 1024, Duration::from_secs(10), None)
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("198.18.0.7 is not a public address"), "{error}");
        assert!(error.contains("VPN, proxy app or DNS filter"), "{error}");
    }

    #[tokio::test]
    async fn the_pinned_source_still_needs_a_dns_answer() {
        let lookup: Lookup = Arc::new(|_host: String| Box::pin(async { Ok(Vec::new()) }));
        let resolver = AddressResolver { lookup, addresses: Addresses::AsResolved };
        let error = resolver.resolve("nodejs.org".parse().unwrap()).await.err().unwrap();
        assert!(error.to_string().contains("did not resolve"), "{error}");
    }

    #[derive(Debug)]
    struct Layer(&'static str, Option<Box<Layer>>);

    impl fmt::Display for Layer {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str(self.0)
        }
    }

    impl std::error::Error for Layer {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            self.1.as_deref().map(|layer| layer as &(dyn std::error::Error + 'static))
        }
    }

    #[test]
    fn the_description_lists_every_cause_once() {
        let error = Layer(
            "error sending request",
            Some(Box::new(Layer(
                "client error (Connect)",
                Some(Box::new(Layer("Connect", Some(Box::new(Layer("tls handshake eof", None)))))),
            ))),
        );
        assert_eq!(describe_error(&error), "error sending request: client error (Connect): tls handshake eof");
        assert_eq!(describe_error(&Layer("plain", None)), "plain");
    }

    fn mirror_with(files: &[(&str, &[u8])]) -> (tempfile::TempDir, MirrorDownloader) {
        let dir = tempfile::tempdir().unwrap();
        for (relative, bytes) in files {
            let path = dir.path().join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        let mirror = MirrorDownloader::new(dir.path());
        (dir, mirror)
    }

    const SECOND: Duration = Duration::from_secs(1);

    #[tokio::test]
    async fn the_mirror_serves_the_file_of_the_url_and_nothing_else() {
        let (_dir, mirror) =
            mirror_with(&[("github.com/Graphrt/graphrt-plugins/releases/download/catalog/index.json", b"{}")]);
        let url = "https://github.com/Graphrt/graphrt-plugins/releases/download/catalog/index.json";
        assert_eq!(mirror.fetch(url, 1024, SECOND, None).await.unwrap(), b"{}");
        // The host is part of the path: the same path on another host is another file.
        let other = "https://example.com/Graphrt/graphrt-plugins/releases/download/catalog/index.json";
        assert!(matches!(mirror.fetch(other, 1024, SECOND, None).await, Err(AppError::NotFound(_))));
        let missing = "https://github.com/Graphrt/graphrt-plugins/releases/download/catalog/index-v2.json";
        let Err(AppError::NotFound(message)) = mirror.fetch(missing, 1024, SECOND, None).await else {
            panic!("expected NotFound")
        };
        assert!(message.contains("offline plugin mirror"), "{message}");
    }

    #[tokio::test]
    async fn the_mirror_keeps_the_size_limit_and_reports_progress() {
        let (_dir, mirror) = mirror_with(&[("nodejs.org/dist/v1/node.tar.xz", b"0123456789")]);
        let url = "https://nodejs.org/dist/v1/node.tar.xz";
        assert!(matches!(mirror.fetch(url, 4, SECOND, None).await, Err(AppError::InvalidInput(_))));
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let progress: ProgressCallback = Arc::new(move |done, total| sink.lock().unwrap().push((done, total)));
        mirror.fetch(url, 100, SECOND, Some(progress)).await.unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![(10, Some(10))]);
    }

    #[tokio::test]
    async fn the_mirror_refuses_ways_out_of_its_folder() {
        let (dir, mirror) = mirror_with(&[("secret.txt", b"no")]);
        for url in [
            "http://github.com/a/b",
            "https://github.com/../secret.txt",
            "https://github.com/a/%2e%2e/secret.txt",
            "https://github.com/a/..%2fsecret.txt",
            "https://github.com/a\\b",
            "https://github.com/",
            "https://github.com//a",
            "not a url",
        ] {
            let result = mirror.fetch(url, 1024, SECOND, None).await;
            assert!(matches!(result, Err(AppError::InvalidInput(_)) | Err(AppError::NotFound(_))), "{url}: {result:?}");
            assert!(result.is_err(), "{url}");
        }
        // A folder is not a file.
        std::fs::create_dir_all(dir.path().join("github.com/a/folder")).unwrap();
        assert!(matches!(
            mirror.fetch("https://github.com/a/folder", 1024, SECOND, None).await,
            Err(AppError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn the_mirror_does_not_post() {
        let (_dir, mirror) = mirror_with(&[]);
        assert!(mirror.post_json("https://api.example.com/search", b"{}".to_vec(), 1024, SECOND).await.is_err());
    }
}
