//! Endpoint URL validation and DNS pinning for outbound requests.
//!
//! Every HTTP request the tool makes goes through this module first:
//! the endpoint URL is parsed and classified, any hostname is resolved,
//! and the client is built with a resolver that only ever dials the
//! addresses validated here. That closes the two ways an endpoint URL
//! can reach somewhere the operator did not intend: a hostile literal
//! address in the URL itself, and a hostname whose DNS answers point at
//! an internal address.
//!
//! Classification is explicit: the address ranges below are checked
//! directly on the parsed `IpAddr`, never on the hostname string, so
//! alternate textual forms of an address (hex, octal, integer, short
//! forms, IPv4-mapped IPv6) cannot slip past. Hostnames resolve through
//! the system resolver and every returned address is classified; a
//! single non-global answer rejects the URL.
//!
//! The redirect policy in this module applies the same rules per hop:
//! redirects stay on the same host, never downgrade https to http, and
//! never carry changed credentials.

use crate::error::MiyoError;
use crate::output::sanitize_url;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::collections::HashMap;
use std::error::Error as _;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use url::Url;

/// Maximum number of redirects followed for one request.
pub(crate) const MAX_REDIRECTS: usize = 10;

/// Options controlling endpoint URL validation.
#[derive(Debug, Clone, Copy, Default)]
pub struct GuardOptions {
    /// Allow loopback, private (RFC1918), and unique-local (ULA) targets,
    /// for local development against a nearby RPC endpoint. Default is
    /// `false`: such targets are rejected. Link-local, multicast,
    /// CGNAT, reserved, documentation, and benchmarking addresses stay
    /// blocked even when this is `true`, and the cloud metadata address
    /// (`169.254.169.254`) is never allowed.
    pub allow_private: bool,
}

/// A URL that passed validation, with the addresses connections must use.
///
/// The `addresses` are the validated resolution results for the URL's
/// host: for an IP literal, the literal itself; for a hostname, every
/// address the system resolver returned, all classified as safe. The
/// HTTP client built from this value dials only these addresses (see
/// [`PinnedResolver`]), so a later DNS answer change cannot redirect a
/// connection somewhere the validation never approved.
#[derive(Debug, Clone)]
pub struct ValidatedEndpoint {
    /// The parsed endpoint URL, userinfo preserved for authentication.
    pub url: Url,
    /// The URL string exactly as supplied by the caller.
    pub original: String,
    /// Normalized host used as the resolver key: lowercase domain
    /// without a trailing dot, or the canonical IP literal.
    pub host: String,
    /// Validated addresses, in resolution order.
    pub addresses: Vec<IpAddr>,
    /// Whether private targets were allowed for this validation.
    pub allow_private: bool,
}

/// The cloud metadata address. It is rejected unconditionally, including
/// when private targets are allowed: no diagnostic run has a reason to
/// reach a cloud metadata service.
pub(crate) const METADATA_ADDR: Ipv4Addr = Ipv4Addr::new(169, 254, 169, 254);

/// Returns a reason when `ip` must never be a diagnostic target, or
/// `None` when it may be used.
///
/// Classification is explicit CIDR matching on the parsed address. The
/// `allow_private` flag permits loopback, RFC1918, and ULA only; every
/// other range below stays blocked either way.
pub(crate) fn blocked_reason(ip: IpAddr, allow_private: bool) -> Option<&'static str> {
    match ip {
        IpAddr::V4(v4) => blocked_reason_v4(v4.octets(), allow_private),
        IpAddr::V6(v6) => {
            // An IPv4-mapped address (`::ffff:a.b.c.d`) is the IPv4
            // address it embeds: classify that, so `::ffff:127.0.0.1`
            // cannot smuggle a loopback address past the check.
            if let Some(v4) = v6.to_ipv4_mapped() {
                return blocked_reason_v4(v4.octets(), allow_private);
            }
            // A deprecated IPv4-compatible address (`::a.b.c.d`) embeds
            // an IPv4 address too — except `::1` (loopback) and `::`
            // (unspecified), which keep their IPv6 meaning: `to_ipv4()`
            // maps `::1` to `0.0.0.1`, which would misclassify the
            // loopback address as unspecified.
            if !v6.is_loopback() && !v6.is_unspecified() {
                if let Some(v4) = v6.to_ipv4() {
                    return blocked_reason_v4(v4.octets(), allow_private);
                }
            }
            blocked_reason_v6(v6.segments(), allow_private)
        }
    }
}

fn blocked_reason_v4(o: [u8; 4], allow_private: bool) -> Option<&'static str> {
    // Cloud metadata first: it sits inside the link-local range, which
    // is blocked anyway, but the reason names the actual danger.
    if o == METADATA_ADDR.octets() {
        return Some("cloud metadata address");
    }
    if o[0] == 0 {
        return Some("unspecified address");
    }
    if o[0] == 127 {
        return (!allow_private).then_some("loopback address");
    }
    if o[0] == 10 {
        return (!allow_private).then_some("private address");
    }
    if o[0] == 100 && (64..=127).contains(&o[1]) {
        return Some("shared address space (CGNAT) address");
    }
    if o[0] == 169 && o[1] == 254 {
        return Some("link-local address");
    }
    if o[0] == 172 && (16..=31).contains(&o[1]) {
        return (!allow_private).then_some("private address");
    }
    if o[0] == 192 && o[1] == 0 && o[2] == 0 {
        return Some("reserved address");
    }
    if o[0] == 192 && o[1] == 0 && o[2] == 2
        || o[0] == 198 && o[1] == 51 && o[2] == 100
        || o[0] == 203 && o[1] == 0 && o[2] == 113
    {
        return Some("documentation address");
    }
    if o[0] == 192 && o[1] == 168 {
        return (!allow_private).then_some("private address");
    }
    if o[0] == 198 && (18..=19).contains(&o[1]) {
        return Some("benchmarking address");
    }
    if o[0] >= 224 && o[0] <= 239 {
        return Some("multicast address");
    }
    if o[0] >= 240 {
        return Some("reserved address");
    }
    None
}

fn blocked_reason_v6(s: [u16; 8], allow_private: bool) -> Option<&'static str> {
    if s == [0, 0, 0, 0, 0, 0, 0, 0] {
        return Some("unspecified address");
    }
    if s == [0, 0, 0, 0, 0, 0, 0, 1] {
        return (!allow_private).then_some("loopback address");
    }
    // Well-known NAT64 prefix: the low 32 bits are an embedded IPv4
    // address, which could be anything — never dial through it.
    if s[0] == 0x0064 && s[1] == 0xff9b && s[2] == 0 && s[3] == 0 && s[4] == 0 && s[5] == 0 {
        return Some("translation-prefix address");
    }
    // Local-use NAT64 prefix: same embedded-IPv4 risk as the
    // well-known prefix, under a locally assigned prefix.
    if s[0] == 0x0064 && s[1] == 0xff9b && s[2] == 0x0001 {
        return Some("translation-prefix address");
    }
    // Discard-only prefix.
    if s[0] == 0x0100 && s[1] == 0 && s[2] == 0 && s[3] == 0 {
        return Some("discard-only address");
    }
    // Teredo transition mechanism.
    if s[0] == 0x2001 && s[1] == 0 {
        return Some("transition-mechanism address");
    }
    // Benchmarking prefix.
    if s[0] == 0x2001 && s[1] == 0x0002 && s[2] == 0 {
        return Some("benchmarking address");
    }
    // Documentation prefix.
    if s[0] == 0x2001 && s[1] == 0x0db8 {
        return Some("documentation address");
    }
    // 6to4 transition mechanism: the embedded IPv4 address is bits
    // 16..48, so it cannot be classified here — reject the prefix.
    if s[0] == 0x2002 {
        return Some("transition-mechanism address");
    }
    // Deprecated site-local prefix.
    if s[0] & 0xffc0 == 0xfec0 {
        return Some("site-local address");
    }
    // Unique-local addresses.
    if s[0] & 0xfe00 == 0xfc00 {
        return (!allow_private).then_some("private address");
    }
    // Link-local.
    if s[0] & 0xffc0 == 0xfe80 {
        return Some("link-local address");
    }
    // Multicast.
    if s[0] & 0xff00 == 0xff00 {
        return Some("multicast address");
    }
    None
}

/// Normalize a domain name for comparison and resolver lookup:
/// lowercase, one trailing dot removed.
fn normalize_domain_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    lower.strip_suffix('.').unwrap_or(&lower).to_string()
}

/// The normalized identity of a URL host, for same-host comparison.
///
/// IP literals compare as parsed addresses (so `127.0.0.1`,
/// `0x7f000001`, and `::ffff:127.0.0.1` are the same host); domains
/// compare as normalized names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NormalizedHost {
    Ip(IpAddr),
    Domain(String),
}

pub(crate) fn normalized_host(url: &Url) -> Option<NormalizedHost> {
    match url.host()? {
        url::Host::Ipv4(v4) => Some(NormalizedHost::Ip(IpAddr::V4(v4))),
        url::Host::Ipv6(v6) => {
            let ip = v6
                .to_ipv4_mapped()
                .map(IpAddr::V4)
                .unwrap_or(IpAddr::V6(v6));
            Some(NormalizedHost::Ip(ip))
        }
        url::Host::Domain(d) => Some(NormalizedHost::Domain(normalize_domain_name(d))),
    }
}

/// The host string used as the pinned-resolver key.
fn resolver_host_key(url: &Url) -> Option<String> {
    match normalized_host(url)? {
        NormalizedHost::Ip(ip) => Some(ip.to_string()),
        NormalizedHost::Domain(d) => Some(d),
    }
}

/// The system resolver: `(host, port)` through `ToSocketAddrs`.
fn system_resolver(host: &str, port: u16) -> std::io::Result<Vec<IpAddr>> {
    let mut out: Vec<IpAddr> = Vec::new();
    for addr in (host, port).to_socket_addrs()? {
        let ip = addr.ip();
        if !out.contains(&ip) {
            out.push(ip);
        }
    }
    Ok(out)
}

/// Validate an endpoint URL synchronously, resolving hostnames through
/// the system resolver.
///
/// This performs one blocking system DNS lookup for domain hosts (the
/// standard library resolver has no async form). Async callers should
/// use [`validate_url`] instead, which runs this on the blocking pool;
/// direct callers of this function accept one blocking lookup per call.
/// IP literals need no lookup at all.
///
/// Errors name the reason and the sanitized URL — never raw credentials
/// or query secrets.
pub fn validate_url_sync(url: &str, opts: &GuardOptions) -> Result<ValidatedEndpoint, MiyoError> {
    validate_url_sync_with_resolver(url, opts, &system_resolver)
}

/// Validate an endpoint URL with an explicit resolver (used by tests to
/// supply controlled DNS answers without touching system DNS).
pub(crate) fn validate_url_sync_with_resolver(
    url: &str,
    opts: &GuardOptions,
    resolve: &dyn Fn(&str, u16) -> std::io::Result<Vec<IpAddr>>,
) -> Result<ValidatedEndpoint, MiyoError> {
    let parsed =
        Url::parse(url).map_err(|e| MiyoError::InvalidUrl(format!("failed to parse URL: {e}")))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(MiyoError::InvalidUrl(format!(
            "unsupported URL scheme '{}'; only http and https are supported",
            parsed.scheme()
        )));
    }
    let host = parsed
        .host()
        .ok_or_else(|| MiyoError::InvalidUrl(format!("URL has no host: {}", sanitize_url(url))))?;
    let port = parsed.port_or_known_default().unwrap_or(80);
    let addresses: Vec<IpAddr> = match host {
        url::Host::Ipv4(v4) => vec![IpAddr::V4(v4)],
        url::Host::Ipv6(v6) => vec![IpAddr::V6(v6)],
        url::Host::Domain(domain) => {
            let resolved = resolve(domain, port).map_err(|e| {
                MiyoError::InvalidUrl(format!(
                    "failed to resolve host '{}': {e}",
                    sanitize_url(domain)
                ))
            })?;
            if resolved.is_empty() {
                return Err(MiyoError::InvalidUrl(format!(
                    "host '{}' did not resolve to any address",
                    sanitize_url(domain)
                )));
            }
            resolved
        }
    };
    for ip in &addresses {
        if let Some(reason) = blocked_reason(*ip, opts.allow_private) {
            return Err(MiyoError::InvalidUrl(format!(
                "endpoint host is a {reason}: {}",
                sanitize_url(url)
            )));
        }
    }
    let host_key = resolver_host_key(&parsed)
        .ok_or_else(|| MiyoError::InvalidUrl(format!("URL has no host: {}", sanitize_url(url))))?;
    Ok(ValidatedEndpoint {
        url: parsed,
        original: url.to_string(),
        host: host_key,
        addresses,
        allow_private: opts.allow_private,
    })
}

/// Validate an endpoint URL without blocking the async runtime: the
/// synchronous validation (including the system DNS lookup) runs on the
/// blocking thread pool.
pub async fn validate_url(url: &str, opts: &GuardOptions) -> Result<ValidatedEndpoint, MiyoError> {
    let url = url.to_string();
    let opts = *opts;
    tokio::task::spawn_blocking(move || validate_url_sync(&url, &opts))
        .await
        .map_err(|_| MiyoError::Other("endpoint validation task failed".to_string()))?
}

/// A DNS resolver that only ever returns addresses validated for one
/// endpoint.
///
/// The map is fixed at construction (one entry per client) and never
/// mutated afterwards: there is no re-resolution, no shared cache across
/// clients, endpoints, or processes, and no fallback to the system
/// resolver. A lookup for any other host fails, so a redirect or a
/// second endpoint can never make this client dial an address the
/// validation never approved. The hostname itself is preserved for the
/// HTTP `Host` header and, by client construction, TLS SNI — only the
/// dial address is pinned. (SNI itself has not been observed in a TLS
/// test: no TLS mock exists.)
#[derive(Debug, Clone)]
pub(crate) struct PinnedResolver {
    pinned: Arc<HashMap<String, Vec<IpAddr>>>,
}

impl PinnedResolver {
    pub(crate) fn new(validated: &ValidatedEndpoint) -> Self {
        let mut map = HashMap::with_capacity(1);
        map.insert(validated.host.clone(), validated.addresses.clone());
        Self {
            pinned: Arc::new(map),
        }
    }

    #[cfg(test)]
    pub(crate) fn from_entries(entries: &[(&str, &[IpAddr])]) -> Self {
        let mut map = HashMap::with_capacity(entries.len());
        for (host, addrs) in entries {
            map.insert(normalize_domain_name(host), addrs.to_vec());
        }
        Self {
            pinned: Arc::new(map),
        }
    }
}

impl Resolve for PinnedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let key = normalize_domain_name(name.as_str());
        let addrs = self.pinned.get(&key).cloned().unwrap_or_default();
        Box::pin(async move {
            if addrs.is_empty() {
                return Err(Box::new(std::io::Error::other(format!(
                    "no pinned resolution for host '{key}'"
                )))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            let iter = addrs.into_iter().map(|ip| SocketAddr::new(ip, 0));
            Ok(Box::new(iter) as Addrs)
        })
    }
}

/// Why a redirect was refused. Pure data, so the policy decision is
/// unit-testable without a live client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RedirectRejection {
    /// More than [`MAX_REDIRECTS`] hops in one chain.
    TooMany,
    /// The hop would downgrade https to http.
    Downgrade,
    /// The hop leaves the origin host.
    CrossHost,
    /// The hop changes the URL credentials.
    UserinfoChanged,
    /// The hop target is a blocked address.
    BlockedTarget(&'static str),
    /// The hop target scheme is not http or https.
    BadScheme,
}

impl RedirectRejection {
    pub(crate) fn describe(self) -> String {
        match self {
            RedirectRejection::TooMany => {
                format!("too many redirects (limit {MAX_REDIRECTS})")
            }
            RedirectRejection::Downgrade => "redirect would downgrade https to http".to_string(),
            RedirectRejection::CrossHost => {
                "redirect to a different host is not allowed".to_string()
            }
            RedirectRejection::UserinfoChanged => "redirect changes URL credentials".to_string(),
            RedirectRejection::BlockedTarget(reason) => {
                format!("redirect target is a {reason}")
            }
            RedirectRejection::BadScheme => {
                "redirect target scheme must be http or https".to_string()
            }
        }
    }
}

/// The error carried by a refused redirect, so the reason survives the
/// request error chain and can be reported instead of a generic
/// "request failed".
#[derive(Debug)]
pub struct RedirectRejected(pub String);

impl std::fmt::Display for RedirectRejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "redirect rejected: {}", self.0)
    }
}

impl std::error::Error for RedirectRejected {}

/// Decide whether one redirect hop may be followed.
///
/// Rules, in order: hop budget, target scheme, no https-to-http
/// downgrade, same host as the origin, unchanged credentials, and the
/// target address must pass the same classification as an initial URL
/// (IP literals are classified directly; a domain target is the same
/// host as the origin, whose addresses were already validated, so no
/// DNS lookup is needed here).
pub(crate) fn decide_redirect(
    origin: &Url,
    previous: &[Url],
    next: &Url,
    allow_private: bool,
) -> Result<(), RedirectRejection> {
    if previous.len() > MAX_REDIRECTS {
        return Err(RedirectRejection::TooMany);
    }
    if !matches!(next.scheme(), "http" | "https") {
        return Err(RedirectRejection::BadScheme);
    }
    let prev_scheme = previous
        .last()
        .map(|u| u.scheme())
        .unwrap_or_else(|| origin.scheme());
    if prev_scheme == "https" && next.scheme() == "http" {
        return Err(RedirectRejection::Downgrade);
    }
    if normalized_host(next) != normalized_host(origin) {
        return Err(RedirectRejection::CrossHost);
    }
    if (next.username(), next.password()) != (origin.username(), origin.password()) {
        return Err(RedirectRejection::UserinfoChanged);
    }
    if let Some(host) = next.host() {
        let blocked = match host {
            url::Host::Ipv4(v4) => blocked_reason(IpAddr::V4(v4), allow_private),
            url::Host::Ipv6(v6) => blocked_reason(IpAddr::V6(v6), allow_private),
            url::Host::Domain(_) => None,
        };
        if let Some(reason) = blocked {
            return Err(RedirectRejection::BlockedTarget(reason));
        }
    }
    Ok(())
}

/// Build the redirect policy for a client: same-host hops only, each
/// re-validated, with the hop budget and downgrade rule from
/// [`decide_redirect`].
pub(crate) fn redirect_policy(origin: &Url, opts: &GuardOptions) -> reqwest::redirect::Policy {
    let origin = origin.clone();
    let allow_private = opts.allow_private;
    reqwest::redirect::Policy::custom(move |attempt| {
        match decide_redirect(&origin, attempt.previous(), attempt.url(), allow_private) {
            Ok(()) => attempt.follow(),
            Err(rejection) => attempt.error(RedirectRejected(rejection.describe())),
        }
    })
}

/// Extract a redirect-policy rejection reason from a reqwest error, if
/// the error chain carries one.
pub(crate) fn redirect_rejection_reason(err: &reqwest::Error) -> Option<String> {
    if !err.is_redirect() {
        return None;
    }
    let mut source = err.source();
    while let Some(e) = source {
        if let Some(rejected) = e.downcast_ref::<RedirectRejected>() {
            return Some(rejected.0.clone());
        }
        source = e.source();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn opts(allow_private: bool) -> GuardOptions {
        GuardOptions { allow_private }
    }

    fn v4(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(a, b, c, d))
    }

    fn v6(s: [u16; 8]) -> IpAddr {
        IpAddr::V6(Ipv6Addr::from(s))
    }

    #[test]
    fn loopback_ipv4_is_rejected() {
        assert!(validate_url_sync("http://127.0.0.1:8080/", &opts(false)).is_err());
        assert!(validate_url_sync("http://127.0.0.1:8080/", &opts(true)).is_ok());
        assert!(validate_url_sync("http://127.53.1.2/", &opts(false)).is_err());
    }

    #[test]
    fn loopback_ipv6_is_rejected() {
        assert!(validate_url_sync("http://[::1]/", &opts(false)).is_err());
        assert!(validate_url_sync("http://[::1]/", &opts(true)).is_ok());
    }

    #[test]
    fn unspecified_address_is_rejected() {
        assert!(validate_url_sync("http://0.0.0.0/", &opts(false)).is_err());
        assert!(validate_url_sync("http://0.0.0.0/", &opts(true)).is_err());
        assert!(validate_url_sync("http://[::]/", &opts(false)).is_err());
        assert!(validate_url_sync("http://[::]/", &opts(true)).is_err());
    }

    #[test]
    fn rfc1918_addresses_are_rejected_without_opt_in() {
        for url in [
            "http://10.0.0.5/",
            "http://172.16.0.9/",
            "http://172.31.255.255/",
            "http://192.168.1.1/",
        ] {
            assert!(
                validate_url_sync(url, &opts(false)).is_err(),
                "{url} must be rejected"
            );
            assert!(
                validate_url_sync(url, &opts(true)).is_ok(),
                "{url} must be allowed with the opt-in"
            );
        }
        // Just outside the 172.16/12 range is global.
        assert!(blocked_reason(v4(172, 32, 0, 1), false).is_none());
        assert!(blocked_reason(v4(172, 15, 0, 1), false).is_none());
    }

    #[test]
    fn ipv6_ula_and_link_local_are_rejected() {
        assert!(validate_url_sync("http://[fd00::1]/", &opts(false)).is_err());
        assert!(validate_url_sync("http://[fd00::1]/", &opts(true)).is_ok());
        assert!(validate_url_sync("http://[fe80::1]/", &opts(false)).is_err());
        // Link-local stays blocked even with the opt-in: it contains
        // the cloud metadata address.
        assert!(validate_url_sync("http://[fe80::1]/", &opts(true)).is_err());
    }

    #[test]
    fn metadata_address_is_rejected_even_with_opt_in() {
        let err = validate_url_sync("http://169.254.169.254/", &opts(true)).unwrap_err();
        assert!(
            err.to_string().contains("metadata"),
            "error must name the metadata address: {err}"
        );
        assert!(validate_url_sync("http://169.254.169.254/", &opts(false)).is_err());
        assert!(validate_url_sync("http://169.254.1.1/", &opts(true)).is_err());
    }

    #[test]
    fn ipv4_mapped_ipv6_is_normalized() {
        assert!(validate_url_sync("http://[::ffff:127.0.0.1]/", &opts(false)).is_err());
        assert!(validate_url_sync("http://[::ffff:127.0.0.1]/", &opts(true)).is_ok());
        assert!(validate_url_sync("http://[::ffff:7f00:1]/", &opts(false)).is_err());
        assert!(validate_url_sync("http://[::ffff:10.0.0.5]/", &opts(false)).is_err());
        // A mapped global address is fine.
        assert!(validate_url_sync("http://[::ffff:93.184.216.34]/", &opts(false)).is_ok());
    }

    #[test]
    fn alternate_ipv4_forms_are_rejected() {
        // Hex, octal, integer, and short forms all parse to 127.0.0.1.
        for url in [
            "http://0x7f000001/",
            "http://0177.0.0.1/",
            "http://2130706433/",
            "http://127.1/",
        ] {
            assert!(
                validate_url_sync(url, &opts(false)).is_err(),
                "{url} must be rejected as loopback"
            );
        }
    }

    #[test]
    fn always_blocked_ranges_stay_blocked_with_opt_in() {
        for ip in [
            v4(100, 64, 0, 1),                           // CGNAT
            v4(192, 0, 0, 1),                            // reserved
            v4(192, 0, 2, 1),                            // documentation
            v4(198, 51, 100, 1),                         // documentation
            v4(203, 0, 113, 1),                          // documentation
            v4(198, 18, 0, 1),                           // benchmarking
            v4(224, 0, 0, 1),                            // multicast
            v4(240, 0, 0, 1),                            // reserved
            v6([0x0064, 0xff9b, 0, 0, 0, 0, 0, 1]),      // NAT64 prefix
            v6([0x0100, 0, 0, 0, 0, 0, 0, 0]),           // discard-only
            v6([0x2001, 0, 0, 0, 0, 0, 0, 1]),           // Teredo
            v6([0x2001, 0x0db8, 0, 0, 0, 0, 0, 1]),      // documentation
            v6([0x2002, 0x7f00, 0x0001, 0, 0, 0, 0, 0]), // 6to4
            v6([0xff02, 0, 0, 0, 0, 0, 0, 1]),           // multicast
        ] {
            assert!(
                blocked_reason(ip, true).is_some(),
                "{ip} must stay blocked even with the opt-in"
            );
        }
    }

    #[test]
    fn benchmarking_prefix_is_blocked() {
        // 2001:2::/48: first, last, and representative addresses stay
        // blocked with and without the opt-in.
        for ip in [
            v6([0x2001, 0x0002, 0, 0, 0, 0, 0, 0]),
            v6([0x2001, 0x0002, 0, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff]),
            v6([0x2001, 0x0002, 0, 0, 0, 0, 0, 1]),
        ] {
            assert!(blocked_reason(ip, false).is_some(), "{ip} must be blocked");
            assert!(blocked_reason(ip, true).is_some(), "{ip} must stay blocked");
        }
        // Just outside the /48 is not a benchmarking address.
        assert!(blocked_reason(v6([0x2001, 0x0002, 1, 0, 0, 0, 0, 0]), false).is_none());
        assert!(blocked_reason(v6([0x2001, 0x0003, 0, 0, 0, 0, 0, 0]), false).is_none());
    }

    #[test]
    fn site_local_prefix_is_blocked() {
        // fec0::/10: first, last, and representative addresses stay
        // blocked with and without the opt-in.
        for ip in [
            v6([0xfec0, 0, 0, 0, 0, 0, 0, 0]),
            v6([
                0xfeff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff,
            ]),
            v6([0xfec0, 0, 0, 0, 0, 0, 0, 1]),
        ] {
            assert!(blocked_reason(ip, false).is_some(), "{ip} must be blocked");
            assert!(blocked_reason(ip, true).is_some(), "{ip} must stay blocked");
        }
        // The neighbors just outside the /10 are blocked for other
        // reasons, and the reason must say so — the boundary is exact.
        assert_eq!(
            blocked_reason(v6([0xfebf, 0, 0, 0, 0, 0, 0, 0]), false),
            Some("link-local address")
        );
        assert_eq!(
            blocked_reason(v6([0xff00, 0, 0, 0, 0, 0, 0, 0]), false),
            Some("multicast address")
        );
    }

    #[test]
    fn local_use_nat64_prefix_is_blocked() {
        // 64:ff9b:1::/48: first, last, and representative addresses
        // stay blocked with and without the opt-in. The representative
        // address embeds 192.0.2.1 in its low bits, the risk this
        // prefix carries.
        for ip in [
            v6([0x0064, 0xff9b, 0x0001, 0, 0, 0, 0, 0]),
            v6([
                0x0064, 0xff9b, 0x0001, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff,
            ]),
            v6([0x0064, 0xff9b, 0x0001, 0, 0, 0, 0xc000, 0x0201]),
        ] {
            assert!(blocked_reason(ip, false).is_some(), "{ip} must be blocked");
            assert!(blocked_reason(ip, true).is_some(), "{ip} must stay blocked");
        }
        // Just outside the /48 is not a translation prefix.
        assert!(blocked_reason(v6([0x0064, 0xff9b, 0x0002, 0, 0, 0, 0, 0]), false).is_none());
        assert!(blocked_reason(v6([0x0064, 0xff9b, 0, 1, 0, 0, 0, 0]), false).is_none());
    }

    #[test]
    fn global_addresses_pass() {
        for ip in [
            v4(93, 184, 216, 34),
            v4(8, 8, 8, 8),
            v6([0x2001, 0x4860, 0, 0, 0, 0, 0, 1]),
        ] {
            assert!(blocked_reason(ip, false).is_none(), "{ip} must pass");
        }
    }

    #[test]
    fn unsupported_scheme_and_missing_host_are_rejected() {
        assert!(validate_url_sync("ftp://example.com/rpc", &opts(false)).is_err());
        assert!(validate_url_sync("https://", &opts(false)).is_err());
        assert!(validate_url_sync("not a url", &opts(false)).is_err());
    }

    fn fake_resolver(
        map: Vec<(String, Vec<IpAddr>)>,
    ) -> impl Fn(&str, u16) -> std::io::Result<Vec<IpAddr>> {
        let map: HashMap<String, Vec<IpAddr>> = map.into_iter().collect();
        move |host: &str, _port: u16| -> std::io::Result<Vec<IpAddr>> {
            map.get(host)
                .cloned()
                .ok_or_else(|| std::io::Error::other("name does not resolve"))
        }
    }

    #[test]
    fn hostname_resolving_to_private_is_rejected() {
        let resolve = fake_resolver(vec![("private.test".to_string(), vec![v4(10, 0, 0, 5)])]);
        assert!(
            validate_url_sync_with_resolver("http://private.test/", &opts(false), &resolve)
                .is_err()
        );
        // Even with the opt-in the resolution is consulted, and a
        // private answer is allowed only for the opt-in ranges.
        assert!(
            validate_url_sync_with_resolver("http://private.test/", &opts(true), &resolve).is_ok()
        );
    }

    #[test]
    fn hostname_resolving_to_public_passes() {
        let resolve = fake_resolver(vec![(
            "public.test".to_string(),
            vec![v4(93, 184, 216, 34)],
        )]);
        let validated =
            validate_url_sync_with_resolver("http://public.test/", &opts(false), &resolve)
                .expect("public hostname must validate");
        assert_eq!(validated.addresses, vec![v4(93, 184, 216, 34)]);
        assert_eq!(validated.host, "public.test");
    }

    #[test]
    fn mixed_public_private_answers_fail_closed() {
        let resolve = fake_resolver(vec![(
            "mixed.test".to_string(),
            vec![v4(93, 184, 216, 34), v4(10, 0, 0, 5)],
        )]);
        assert!(
            validate_url_sync_with_resolver("http://mixed.test/", &opts(false), &resolve).is_err(),
            "any non-global answer must reject the hostname"
        );
        assert!(
            validate_url_sync_with_resolver("http://mixed.test/", &opts(true), &resolve).is_ok(),
            "the opt-in permits the private member of the mix"
        );
    }

    #[test]
    fn unresolvable_and_empty_answers_are_rejected() {
        let resolve = fake_resolver(vec![]);
        assert!(
            validate_url_sync_with_resolver("http://missing.test/", &opts(false), &resolve)
                .is_err()
        );
        let empty = fake_resolver(vec![("empty.test".to_string(), vec![])]);
        assert!(
            validate_url_sync_with_resolver("http://empty.test/", &opts(false), &empty).is_err()
        );
    }

    #[test]
    fn localhost_resolves_to_loopback() {
        // Real system resolver: localhost is 127.0.0.1 / ::1 here.
        assert!(validate_url_sync("http://localhost:8080/", &opts(false)).is_err());
        let validated = validate_url_sync("http://localhost:8080/", &opts(true))
            .expect("localhost must validate with the opt-in");
        assert!(
            validated
                .addresses
                .iter()
                .any(|ip| *ip == v4(127, 0, 0, 1) || *ip == v6([0, 0, 0, 0, 0, 0, 0, 1])),
            "localhost must resolve to loopback: {:?}",
            validated.addresses
        );
    }

    #[test]
    fn validation_errors_never_leak_credentials() {
        let err = validate_url_sync("http://user:secret@127.0.0.1/?api_key=leaked", &opts(false))
            .unwrap_err();
        let text = err.to_string();
        assert!(!text.contains("secret"), "error leaks password: {text}");
        assert!(!text.contains("leaked"), "error leaks query secret: {text}");
        assert!(text.contains("REDACTED"), "error should redact: {text}");
    }

    fn url(s: &str) -> Url {
        Url::parse(s).expect("valid test URL")
    }

    #[test]
    fn redirect_same_host_same_scheme_is_allowed() {
        let origin = url("http://example.com/rpc");
        let prev = [origin.clone()];
        assert!(decide_redirect(&origin, &prev, &url("http://example.com/other"), false).is_ok());
        // Same host, different port: still the same host.
        assert!(
            decide_redirect(&origin, &prev, &url("http://example.com:8080/other"), false).is_ok()
        );
        // Host spelling variants are the same host.
        assert!(decide_redirect(&origin, &prev, &url("http://EXAMPLE.COM./other"), false).is_ok());
    }

    #[test]
    fn redirect_cross_host_is_rejected() {
        let origin = url("http://example.com/rpc");
        let prev = [origin.clone()];
        assert_eq!(
            decide_redirect(&origin, &prev, &url("http://other.example/rpc"), false),
            Err(RedirectRejection::CrossHost)
        );
        // A public-to-public cross-host hop is rejected too: the
        // policy is same-host-only.
        assert_eq!(
            decide_redirect(
                &origin,
                &prev,
                &url("https://nodes.provider.net/rpc"),
                false
            ),
            Err(RedirectRejection::CrossHost)
        );
    }

    #[test]
    fn redirect_downgrade_is_rejected_and_upgrade_allowed() {
        let origin = url("https://example.com/rpc");
        let prev = [origin.clone()];
        assert_eq!(
            decide_redirect(&origin, &prev, &url("http://example.com/rpc"), false),
            Err(RedirectRejection::Downgrade)
        );
        let origin = url("http://example.com/rpc");
        let prev = [origin.clone()];
        assert!(decide_redirect(&origin, &prev, &url("https://example.com/rpc"), false).is_ok());
        assert!(decide_redirect(&origin, &prev, &url("http://example.com/rpc"), false).is_ok());
    }

    #[test]
    fn redirect_hop_budget_is_ten() {
        let origin = url("http://example.com/");
        // previous holds the initial URL plus each hop already taken:
        // 10 previous entries means 10 hops were followed, so the 11th
        // hop is the first one over budget.
        let prev: Vec<Url> = (0..10).map(|_| origin.clone()).collect();
        assert!(decide_redirect(&origin, &prev, &url("http://example.com/1"), false).is_ok());
        let prev: Vec<Url> = (0..11).map(|_| origin.clone()).collect();
        assert_eq!(
            decide_redirect(&origin, &prev, &url("http://example.com/1"), false),
            Err(RedirectRejection::TooMany)
        );
    }

    #[test]
    fn redirect_userinfo_change_is_rejected() {
        let origin = url("http://user:pass@example.com/rpc");
        let prev = [origin.clone()];
        assert_eq!(
            decide_redirect(
                &origin,
                &prev,
                &url("http://user:other@example.com/rpc"),
                false
            ),
            Err(RedirectRejection::UserinfoChanged)
        );
        assert_eq!(
            decide_redirect(&origin, &prev, &url("http://example.com/rpc"), false),
            Err(RedirectRejection::UserinfoChanged)
        );
        assert!(decide_redirect(
            &origin,
            &prev,
            &url("http://user:pass@example.com/other"),
            false
        )
        .is_ok());
    }

    #[test]
    fn redirect_to_blocked_literal_is_rejected() {
        // Same host, loopback target, no opt-in: the target check fires
        // on the parsed address, so the hex form cannot smuggle it past.
        let origin = url("http://127.0.0.1:8080/rpc");
        let prev = [origin.clone()];
        assert_eq!(
            decide_redirect(&origin, &prev, &url("http://0x7f000001:8080/rpc"), false),
            Err(RedirectRejection::BlockedTarget("loopback address")),
            "hex-form loopback must be classified, not string-compared"
        );
        // With the opt-in the same hop is allowed: loopback is permitted.
        assert!(decide_redirect(&origin, &prev, &url("http://0x7f000001:8080/rpc"), true).is_ok());
    }

    #[test]
    fn redirect_bad_scheme_is_rejected() {
        let origin = url("http://example.com/rpc");
        let prev = [origin.clone()];
        assert_eq!(
            decide_redirect(&origin, &prev, &url("ftp://example.com/rpc"), false),
            Err(RedirectRejection::BadScheme)
        );
    }

    #[tokio::test]
    async fn pinned_resolver_returns_only_pinned_addresses() {
        let resolver = PinnedResolver::from_entries(&[("pinned.test", &[v4(127, 0, 0, 1)])]);
        let name: Name = "pinned.test".parse().expect("valid name");
        let addrs: Vec<SocketAddr> = resolver
            .resolve(name)
            .await
            .expect("pinned host must resolve")
            .collect();
        assert_eq!(addrs, vec![SocketAddr::new(v4(127, 0, 0, 1), 0)]);
        // Case and trailing-dot variants hit the same entry.
        let name: Name = "PINNED.TEST.".parse().expect("valid name");
        let addrs: Vec<SocketAddr> = resolver
            .resolve(name)
            .await
            .expect("normalized name must resolve")
            .collect();
        assert_eq!(addrs, vec![SocketAddr::new(v4(127, 0, 0, 1), 0)]);
        // Any other host fails: no fallback to the system resolver.
        let name: Name = "other.test".parse().expect("valid name");
        assert!(resolver.resolve(name).await.is_err());
    }

    #[tokio::test]
    async fn pinned_resolver_answers_are_stable_across_calls() {
        let resolver = PinnedResolver::from_entries(&[(
            "stable.test",
            &[v4(93, 184, 216, 34), v4(93, 184, 216, 35)],
        )]);
        let first: Vec<SocketAddr> = resolver
            .resolve("stable.test".parse().expect("valid name"))
            .await
            .expect("first resolution")
            .collect();
        let second: Vec<SocketAddr> = resolver
            .resolve("stable.test".parse().expect("valid name"))
            .await
            .expect("second resolution")
            .collect();
        assert_eq!(first, second, "pinned answers must not change");
    }

    #[tokio::test]
    async fn pinned_resolvers_do_not_share_state() {
        let a = PinnedResolver::from_entries(&[("a.test", &[v4(127, 0, 0, 1)])]);
        let b = PinnedResolver::from_entries(&[("a.test", &[v4(10, 0, 0, 5)])]);
        let first: Vec<SocketAddr> = a
            .resolve("a.test".parse().expect("valid name"))
            .await
            .expect("a resolves")
            .collect();
        let second: Vec<SocketAddr> = b
            .resolve("a.test".parse().expect("valid name"))
            .await
            .expect("b resolves")
            .collect();
        assert_ne!(first, second, "each resolver keeps its own map");
    }
}
