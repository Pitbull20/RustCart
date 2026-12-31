//! The way out to the network: https only, only domains from the manifest, only public addresses.
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

pub const MAX_BODY: usize = 1 << 20;

/// Whether a module may connect to this address.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => public_v6(v6),
    }
}
fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || a == 0
        || a >= 240
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b == 18 || b == 19)))
}
fn public_v6(ip: Ipv6Addr) -> bool {
    // Addresses with an IPv4 inside are judged by it.
    if let Some(v4) = ip.to_ipv4_mapped() {
        return public_v4(v4);
    }
    let s = ip.segments();
    if s[0] == 0x64 && s[1] == 0xff9b {
        return public_v4(Ipv4Addr::from(((s[6] as u32) << 16) | s[7] as u32));
    }
    if s[0] == 0x2002 {
        return public_v4(Ipv4Addr::from(((s[1] as u32) << 16) | s[2] as u32));
    }
    // Only 2000::/3 is global; documentation and Teredo are not.
    (s[0] & 0xe000) == 0x2000 && !(s[0] == 0x2001 && (s[1] == 0xdb8 || s[1] == 0))
}

/// Gives the client only public addresses. The connection goes to exactly these, so the address
/// cannot change between the check and the connection.
pub struct GuardedResolver {
    /// For tests only: domain to addresses instead of real DNS.
    pub fake: HashMap<String, Vec<IpAddr>>,
}
impl Resolve for GuardedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        let fake = self.fake.get(&host).cloned();
        Box::pin(async move {
            let found: Vec<IpAddr> = match fake {
                Some(ips) => ips,
                None => tokio::net::lookup_host((host.as_str(), 443)).await?.map(|a| a.ip()).collect(),
            };
            let ok: Vec<SocketAddr> = found.into_iter().filter(|ip| is_public(*ip)).map(|ip| SocketAddr::new(ip, 0)).collect();
            if ok.is_empty() {
                return Err(format!("{host}: internal or unknown address").into());
            }
            Ok(Box::new(ok.into_iter()) as Addrs)
        })
    }
}

#[cfg(feature = "testing")]
type Answer = Arc<dyn Fn(&str, &[u8]) -> Vec<u8> + Send + Sync>;

/// Where permitted requests go.
#[derive(Clone)]
pub enum Upstream {
    /// The real network through `GuardedResolver`.
    Internet(reqwest::Client),
    /// After all checks the request goes to a local stand-in.
    #[cfg(feature = "testing")]
    Mock { client: reqwest::Client, base: String },
    /// A ready answer without the network, to measure the module alone.
    #[cfg(feature = "testing")]
    Canned(Answer),
}

impl Upstream {
    pub fn internet(fake: HashMap<String, Vec<IpAddr>>) -> Self {
        let client = reqwest::Client::builder()
            .https_only(true)
            // Redirects are returned to the module: its next request passes the same checks.
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .dns_resolver(Arc::new(GuardedResolver { fake }))
            .build()
            .expect("http client");
        Upstream::Internet(client)
    }
    #[cfg(feature = "testing")]
    pub fn canned(reply: impl Fn(&str, &[u8]) -> Vec<u8> + Send + Sync + 'static) -> Self {
        Upstream::Canned(Arc::new(reply))
    }
    #[cfg(feature = "testing")]
    pub fn mock(base: String) -> Self {
        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).no_proxy().build().expect("http client");
        Upstream::Mock { client, base }
    }
}

/// Checks the address against the manifest.
pub fn check_url(raw: &str, allowed: &[String]) -> Result<url::Url, String> {
    let url = url::Url::parse(raw).map_err(|e| e.to_string())?;
    if url.scheme() != "https" {
        return Err("only https is allowed".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("credentials in the address are not allowed".into());
    }
    if url.port().is_some() {
        return Err("a custom port is not allowed".into());
    }
    match url.host() {
        Some(url::Host::Domain(d)) if allowed.iter().any(|a| a == d) => Ok(url),
        Some(h) => Err(format!("{h} is not in the module's permissions")),
        None => Err("no domain in the address".into()),
    }
}
