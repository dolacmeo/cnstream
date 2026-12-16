//! Forwarding policy: domain allowlist, port allowlist and SSRF guard (DNS re-check).

use std::net::IpAddr;

use crate::config::rules::ForwardRule;

/// Reason a target was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Host not in the allowlist.
    HostNotAllowed,
    /// Port not in the allowlist.
    PortNotAllowed,
    /// Scheme is not http/https.
    SchemeNotAllowed,
    /// Resolved to a private / loopback / link-local / multicast address.
    PrivateAddress,
    /// DNS resolution failed.
    DnsFailed,
}

impl Refusal {
    /// Stable error code for the Problem body.
    pub fn code(&self) -> &'static str {
        match self { Refusal::HostNotAllowed => "forward_host_not_allowed", Refusal::PortNotAllowed => "forward_port_not_allowed", Refusal::SchemeNotAllowed => "forward_scheme_not_allowed", Refusal::PrivateAddress => "forward_private_address", Refusal::DnsFailed => "forward_dns_failed" }
    }
}

/// Checks a target URL against the forward rule.
#[derive(Clone)]
pub struct Policy<'a> {
    rule: &'a ForwardRule,
    /// Ports this policy lets through: `ports` for /p/, `probe_ports` (or `ports`) for the probe.
    ports: Vec<u16>,
}

impl<'a> Policy<'a> {
    /// Wrap a rule.
    pub fn new(rule: &'a ForwardRule) -> Self { Self { rule, ports: rule.ports.clone() } }

    /// Policy for the reachability probe: same host allowlist and SSRF guard, wider port list.
    pub fn for_probe(rule: &'a ForwardRule) -> Self {
        let ports = if rule.probe_ports.is_empty() { rule.ports.clone() } else { rule.probe_ports.clone() };
        Self { rule, ports }
    }

    /// Static checks: scheme, host allowlist, port.
    pub fn check_static(&self, url: &url::Url) -> Result<(), Refusal> {
        if !matches!(url.scheme(), "http" | "https") { return Err(Refusal::SchemeNotAllowed); }
        let host = url.host_str().unwrap_or_default().trim_matches('[').trim_matches(']').to_ascii_lowercase();
        if host.is_empty() { return Err(Refusal::HostNotAllowed); }
        let allowed = self.rule.allow_domains.iter().any(|d| d == "*" || host == d.to_ascii_lowercase() || host.ends_with(&format!(".{}", d.to_ascii_lowercase())));
        if !allowed { return Err(Refusal::HostNotAllowed); }
        let port = url.port_or_known_default().unwrap_or(443);
        if !self.ports.contains(&port) { return Err(Refusal::PortNotAllowed); }
        Ok(())
    }

    fn private_allowed(&self, host: &str) -> bool {
        self.rule.allow_private_hosts.iter().any(|h| h.eq_ignore_ascii_case(host))
    }
}

/// True when an IP is loopback / private / link-local / multicast / unspecified.
pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local() || v.is_multicast() || v.is_unspecified() || v.is_broadcast() || v.is_documentation(),
        IpAddr::V6(v) => v.is_loopback() || v.is_multicast() || v.is_unicast_link_local() || v.is_unique_local() || v.is_unspecified(),
    }
}

/// Resolve host and refuse when any address is private (unless the host is explicitly allowed).
    pub async fn resolve_checked(policy: &Policy<'_>, url: &url::Url) -> Result<Vec<std::net::SocketAddr>, Refusal> {
    let host = url.host_str().unwrap_or_default().trim_matches('[').trim_matches(']').to_string();
    let port = url.port_or_known_default().unwrap_or(443);
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_private_ip(ip) && !policy.private_allowed(&host) { return Err(Refusal::PrivateAddress); }
        return Ok(vec![std::net::SocketAddr::new(ip, port)]);
    }
    let addrs: Vec<std::net::SocketAddr> = match tokio::net::lookup_host((host.as_str(), port)).await {
        Ok(it) => it.collect(),
        Err(_) => return Err(Refusal::DnsFailed),
    };
    if addrs.is_empty() { return Err(Refusal::DnsFailed); }
    if !policy.private_allowed(&host) && addrs.iter().any(|a| is_private_ip(a.ip())) { return Err(Refusal::PrivateAddress); }
    Ok(addrs)
}
