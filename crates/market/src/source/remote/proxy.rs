//! Only a pinned KeyWake release may use an explicitly configured local CONNECT proxy.
//! Keep origin DNS local: send a checked numeric address to CONNECT, then let
//! rustls authenticate the original DNS name inside that tunnel.
use super::*;
use std::net::{Ipv4Addr, SocketAddrV4};
use ureq::unversioned::transport::{
    ConnectProxyConnector, ConnectionDetails, Connector, RustlsConnector, TcpConnector,
};

// Only the proxy socket may be local. HTTPS destinations never take this branch.
pub(super) fn local_hop(uri: &Uri, config: &Config, addr: std::net::SocketAddr) -> bool {
    uri.scheme_str() == Some("http")
        && config.proxy().is_some_and(|p| p.uri() == uri)
        && uri.host() == Some("127.0.0.1")
        && addr.ip() == Ipv4Addr::LOCALHOST
        && Some(addr.port()) == uri.port_u16()
}

fn official(url: &Url) -> bool {
    if url.as_str() == crate::store::PUBLISHED {
        return true;
    }
    url.scheme() == "https"
        && url.host_str() == Some("github.com")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && matches!(url.path().split('/').collect::<Vec<_>>().as_slice(),
            ["","fynntang","KeyWake","releases","download",tag,file]
            if tag.starts_with('v') && file.ends_with(".zip") && [tag,file].iter().all(|s|s.bytes().all(|b|b.is_ascii_alphanumeric() || b"._-".contains(&b))))
}

fn configured(raw: &str, bypass: &str) -> Option<ureq::Proxy> {
    let raw = raw.trim();
    let value = if raw.contains('=') {
        raw.split(';')
            .filter_map(|s| s.trim().split_once('='))
            .find(|(k, _)| k.eq_ignore_ascii_case("https"))?
            .1
    } else {
        raw
    };
    let socket = value
        .strip_prefix("http://")
        .unwrap_or(value)
        .trim_end_matches('/')
        .parse::<SocketAddrV4>()
        .ok()?;
    if *socket.ip() != Ipv4Addr::LOCALHOST || socket.port() == 0 {
        return None;
    }
    let mut builder = ureq::Proxy::builder(ureq::ProxyProtocol::Http)
        .host("127.0.0.1")
        .port(socket.port());
    for entry in bypass
        .split([';', ','])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        builder = builder.no_proxy(entry.strip_suffix(":443").unwrap_or(entry));
    }
    builder.build().ok()
}

#[cfg(windows)]
fn system() -> Option<ureq::Proxy> {
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        Networking::WinHttp::{
            WINHTTP_CURRENT_USER_IE_PROXY_CONFIG, WinHttpGetIEProxyConfigForCurrentUser,
        },
    };
    // WinHTTP returns three independently allocated, NUL-terminated strings.
    // Never evaluate the PAC URL or perform automatic proxy discovery.
    unsafe {
        let mut c = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
        if WinHttpGetIEProxyConfigForCurrentUser(&mut c) == 0 {
            return None;
        }
        let string = |p: *mut u16| {
            let mut len = 0;
            if !p.is_null() {
                while len < 32768 && *p.add(len) != 0 {
                    len += 1
                }
                if len < 32768 {
                    return String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
                }
            }
            String::new()
        };
        let proxy = configured(&string(c.lpszProxy), &string(c.lpszProxyBypass));
        for p in [c.lpszProxy, c.lpszProxyBypass, c.lpszAutoConfigUrl] {
            if !p.is_null() {
                GlobalFree(p.cast());
            }
        }
        proxy
    }
}

pub(super) fn for_release(url: &Url) -> Option<ureq::Proxy> {
    if !official(url) {
        return None;
    }
    if let Some(raw) = std::env::var_os("HTTPS_PROXY").or_else(|| std::env::var_os("https_proxy")) {
        return configured(
            raw.to_str()?,
            &std::env::var("NO_PROXY")
                .or_else(|_| std::env::var("no_proxy"))
                .unwrap_or_default(),
        );
    }
    #[cfg(windows)]
    return system();
    #[cfg(not(windows))]
    None
}

#[derive(Debug)]
struct Tunnel(usize);
impl Connector for Tunnel {
    type Out = <ConnectProxyConnector as Connector>::Out;
    fn connect(
        &self,
        d: &ConnectionDetails,
        chain: Option<()>,
    ) -> Result<Option<Self::Out>, Error> {
        let Some(proxy) = d.config.proxy() else {
            return Ok(None);
        };
        if proxy.is_no_proxy(d.uri) {
            return Ok(None);
        }
        if d.uri.scheme_str() != Some("https")
            || !matches!(
                d.uri.host(),
                Some(
                    "github.com"
                        | "release-assets.githubusercontent.com"
                        | "objects.githubusercontent.com"
                        | "raw.githubusercontent.com"
                )
            )
            || d.uri.port_u16().is_some_and(|p| p != 443)
        {
            return Err(Error::HostNotFound);
        }
        let addresses = PublicResolver.resolve(d.uri, d.config, d.timeout)?;
        let addr = addresses
            .iter()
            .filter(|a| a.is_ipv4())
            .nth(self.0)
            .or_else(|| addresses.iter().find(|a| a.is_ipv4()))
            .ok_or(Error::HostNotFound)?;
        let target: Uri = format!("https://{addr}/")
            .parse()
            .map_err(|_| Error::HostNotFound)?;
        let connect = ConnectionDetails {
            uri: &target,
            addrs: addresses,
            config: d.config,
            request_level: d.request_level,
            resolver: d.resolver,
            now: d.now,
            timeout: d.timeout,
            current_time: d.current_time.clone(),
            run_connector: d.run_connector.clone(),
            register_shutdown: d.register_shutdown.clone(),
        };
        let tunnel = ConnectProxyConnector::default().connect(&connect, chain)?;
        if tunnel.is_none() {
            return Err(Error::HostNotFound);
        }
        Ok(tunnel)
    }
}

pub(super) fn agent(config: Config, attempt: usize) -> Agent {
    Agent::with_parts(
        config,
        Tunnel(attempt)
            .chain(TcpConnector::default())
            .chain(RustlsConnector::default()),
        PublicResolver,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proxy_is_not_an_allowed_destination() {
        let proxy = configured("127.0.0.1:8080", "").unwrap();
        let cfg = config(Some(proxy.clone()));
        let addr = "127.0.0.1:8080".parse().unwrap();
        assert!(local_hop(proxy.uri(), &cfg, addr));
        assert!(!local_hop(proxy.uri(), &config(None), addr));
        assert!(!local_hop(
            proxy.uri(),
            &cfg,
            "127.0.0.1:80".parse().unwrap()
        ));
        assert!(!local_hop(
            proxy.uri(),
            &cfg,
            "10.0.0.1:8080".parse().unwrap()
        ));
        assert!(!local_hop(
            &"https://127.0.0.1:8080/".parse().unwrap(),
            &cfg,
            addr
        ));
        assert!(url("https://127.0.0.1:8080/").is_err());
    }
    #[test]
    fn only_fixed_release_and_explicit_loopback_proxy() {
        let path = "https://github.com/fynntang/KeyWake/releases/download/v1/todo.zip";
        assert!(official(&Url::parse(path).unwrap()));
        for url in [
            path.replace("KeyWake", "other"),
            path.replace("github.com", "github.com.invalid"),
            path.replace("https:", "http:"),
            format!("{path}?token=x"),
            path.replace("v1", "latest"),
        ] {
            assert!(!official(&Url::parse(&url).unwrap()));
        }
        for raw in [
            "",
            "http://u:p@127.0.0.1:8888",
            "http://127.0.0.1:0",
            "10.0.0.1:3128",
            "https://example.org",
            "127.0.0.1:90/path",
            "http=127.0.0.1:3128",
        ] {
            assert!(configured(raw, "").is_none());
        }
        let p = configured(
            "http=127.0.0.1:81;https=127.0.0.1:8080",
            "<local>;github.com",
        )
        .unwrap();
        assert!(p.is_no_proxy(&path.parse().unwrap()));
        assert_eq!(p.uri().port_u16(), Some(8080));
    }
}
