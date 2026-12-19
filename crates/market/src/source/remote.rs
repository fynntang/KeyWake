mod proxy;
use super::{ADDRESS, LIMIT};
use crate::Progress;
use keywake_catalog::public_ip as public;
use std::{
    io::Read,
    time::{Duration, Instant},
};
use ureq::{
    Agent, Body, Error,
    config::Config,
    http::{
        Response, Uri,
        header::{CONTENT_LENGTH, LOCATION},
    },
    unversioned::{
        resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
};
use url::Url;

const NETWORK: &str = "market_network";
const TIMEOUT: &str = "market_timeout";
const REDIRECT: &str = "market_redirect";
const HTTP: &str = "market_http";

#[derive(Debug)]
struct PublicResolver;

impl Resolver for PublicResolver {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, Error> {
        // Check the actual addresses handed to the connector, not an earlier DNS lookup.
        let addresses = DefaultResolver::default().resolve(uri, config, timeout)?;
        if addresses
            .iter()
            .all(|addr| public(addr.ip()) || proxy::local_hop(uri, config, *addr))
        {
            Ok(addresses)
        } else {
            Err(Error::HostNotFound)
        }
    }
}

fn parse(input: &str, signed_asset: bool) -> Result<Url, &'static str> {
    keywake_catalog::public_https_url(input)
        .filter(|url| signed_asset || url.query().is_none())
        .ok_or(ADDRESS)
}

pub(super) fn url(input: &str) -> Result<Url, &'static str> {
    parse(input, false)
}

fn redirect(from: &Url, location: &str) -> Result<Url, &'static str> {
    if from.as_str() == crate::store::PUBLISHED {
        return Err(REDIRECT);
    }
    if location.contains('\\') || location.chars().any(char::is_control) {
        return Err(REDIRECT);
    }
    let to = from.join(location).map_err(|_| REDIRECT)?;
    // Only GitHub's own release redirect may carry a short-lived signed URL.
    // It is never returned to the caller, persisted or reused as a source.
    let release = from.host_str() == Some("github.com")
        && from.port().is_none()
        && matches!(
            from.path().split('/').collect::<Vec<_>>().as_slice(),
            ["", _, _, "releases", "download", _, _]
                | ["", _, _, "releases", "latest", "download", _]
        )
        && to.port().is_none()
        && matches!(
            to.host_str(),
            Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com")
        );
    if from.origin() != to.origin() && !release {
        return Err(REDIRECT);
    }
    parse(to.as_str(), release).map_err(|_| REDIRECT)
}

pub(crate) fn public_agent() -> Agent {
    Agent::with_parts(config(None), DefaultConnector::default(), PublicResolver)
}

fn config(proxy: Option<ureq::Proxy>) -> Config {
    // ring avoids embedding the build user's native source paths. It supports
    // conventional TLS 1.2/1.3 suites, not hybrid post-quantum key exchange.
    #[allow(deprecated)]
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(rustls::crypto::ring::default_provider().into())
        .build();
    Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .proxy(proxy)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_resolve(Some(Duration::from_secs(5)))
        .build()
}

pub(super) fn read(
    url: Url,
    limit: usize,
    progress: &dyn Fn(Progress),
) -> Result<Vec<u8>, &'static str> {
    let now = Instant::now();
    let Some(p) = proxy::for_release(&url) else {
        return download(
            public_agent(),
            url,
            limit,
            now + Duration::from_secs(30),
            progress,
        );
    };
    // Retry a dropped proxy connection once, using another validated address
    // when possible. Never fall back to direct access or retry bad packages.
    let deadline = now + Duration::from_secs(90);
    let cfg = config(Some(p));
    match download(
        proxy::agent(cfg.clone(), 0),
        url.clone(),
        limit,
        deadline,
        progress,
    ) {
        Err(NETWORK | TIMEOUT) if Instant::now() < deadline => {
            progress(Progress::Download {
                received: 0,
                total: None,
            });
            download(proxy::agent(cfg, 1), url, limit, deadline, progress)
        }
        result => result,
    }
}

fn download(
    agent: Agent,
    url: Url,
    limit: usize,
    deadline: Instant,
    progress: &dyn Fn(Progress),
) -> Result<Vec<u8>, &'static str> {
    fetch_with_progress(url, limit, progress, |u| {
        let left = deadline
            .checked_duration_since(Instant::now())
            .ok_or(Error::Timeout(ureq::Timeout::Global))?;
        agent
            .get(u.as_str())
            .config()
            .timeout_global(Some(left))
            .build()
            .call()
    })
}

fn connection_error(err: Error) -> &'static str {
    match err {
        Error::Timeout(_) => TIMEOUT,
        _ => NETWORK,
    }
}

fn fetch_with_progress(
    mut url: Url,
    limit: usize,
    progress: &dyn Fn(Progress),
    mut get: impl FnMut(&Url) -> Result<Response<Body>, Error>,
) -> Result<Vec<u8>, &'static str> {
    for hop in 0..=3 {
        let mut response = get(&url).map_err(connection_error)?;
        match response.status().as_u16() {
            301 | 302 | 303 | 307 | 308 if hop < 3 => {
                let location = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|h| h.to_str().ok())
                    .ok_or(REDIRECT)?;
                url = redirect(&url, location)?;
            }
            300..=399 => return Err(REDIRECT),
            200 => {
                let total = response
                    .headers()
                    .get(CONTENT_LENGTH)
                    .and_then(|h| h.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok());
                if total.is_some_and(|n| n > limit as u64) {
                    return Err(LIMIT);
                }
                let mut body = response.body_mut().as_reader();
                let mut bytes = Vec::new();
                let mut buf = [0; 32 * 1024];
                let mut last = None;
                loop {
                    let n = body
                        .read(&mut buf)
                        .map_err(|e| connection_error(e.into()))?;
                    if n == 0 {
                        if total.is_some_and(|n| n != bytes.len() as u64) {
                            return Err(NETWORK);
                        }
                        if total.is_none() {
                            progress(Progress::Download {
                                received: bytes.len() as u64,
                                total,
                            });
                        }
                        return Ok(bytes);
                    }
                    if n > limit - bytes.len() {
                        return Err(LIMIT);
                    }
                    bytes.extend_from_slice(&buf[..n]);
                    let received = bytes.len() as u64;
                    if last.is_none_or(|t: Instant| t.elapsed() >= Duration::from_millis(80))
                        || total == Some(received)
                    {
                        progress(Progress::Download { received, total });
                        last = Some(Instant::now());
                    }
                }
            }
            _ => return Err(HTTP),
        }
    }
    Err(REDIRECT)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fetch(
        url: Url,
        limit: usize,
        get: impl FnMut(&Url) -> Result<Response<Body>, Error>,
    ) -> Result<Vec<u8>, &'static str> {
        fetch_with_progress(url, limit, &|_| {}, get)
    }

    #[test]
    fn streamed_bytes_precede_completion_and_timeout_has_its_own_message() {
        let url = url("https://example.org/package.zip").unwrap();
        let len = 98_304;
        for total in [Some(len as u64), None] {
            let reports = std::cell::RefCell::new(Vec::new());
            let data =
                fetch_with_progress(url.clone(), len, &|p| reports.borrow_mut().push(p), |_| {
                    let mut r = Response::builder();
                    if let Some(n) = total {
                        r = r.header(CONTENT_LENGTH, n);
                    }
                    Ok(r.body(Body::builder().data(vec![1; len])).unwrap())
                })
                .unwrap();
            assert_eq!(data.len(), len);
            let reports = reports.into_inner();
            assert!(
                matches!(reports[0], Progress::Download {received, total:t} if received > 0 && received < len as u64 && t==total)
            );
            assert_eq!(
                reports.last(),
                Some(&Progress::Download {
                    received: len as u64,
                    total
                })
            );
        }
        assert_eq!(
            fetch(url, len, |_| Err(Error::Timeout(ureq::Timeout::Global))),
            Err("market_timeout")
        );
    }
    #[test]
    #[ignore = "network: downloads the published KeyWake scratchpad, never runs it"]
    fn published_archive() {
        let link = std::env::var("KEYWAKE_TEST_URL").unwrap();
        let expected = std::env::var("KEYWAKE_TEST_SHA").unwrap();
        let target = url(&link).unwrap();
        assert!(proxy::for_release(&target).is_some(), "No local proxy");
        let data = read(target, crate::store::PACKAGE_LIMIT, &|_| {}).unwrap();
        assert!(crate::install::matches_sha(&data, &expected));
    }

    #[test]
    fn socket_filter_rejects_special_use_ipv4_and_ipv6() {
        for addr in [
            "0.0.0.0",
            "127.0.0.1",
            "100.64.1.1",
            "169.254.169.254",
            "198.18.0.1",
            "255.255.255.255",
            "::1",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "2002:c0a8:1::1",
        ] {
            assert!(!public(addr.parse().unwrap()), "{addr}");
        }
        for addr in ["1.1.1.1", "2606:4700:4700::1111"] {
            assert!(public(addr.parse().unwrap()));
        }
    }

    #[test]
    fn mock_https_enforces_body_and_response_limits() {
        let index = url("https://example.org/index.json").unwrap();
        let response = |_: &Url| Ok(Response::new(Body::builder().data(b"abcd".to_vec())));
        assert_eq!(fetch(index.clone(), 4, response).unwrap(), b"abcd");
        assert_eq!(fetch(index.clone(), 3, response), Err(LIMIT));
        assert_eq!(
            fetch(index.clone(), 3, |_| Ok(Response::builder()
                .header(CONTENT_LENGTH, "999")
                .body(Body::builder().data(vec![]))
                .unwrap())),
            Err(LIMIT)
        );
        assert_eq!(
            fetch(index.clone(), 4, |_| Err(Error::HostNotFound)),
            Err(NETWORK)
        );
        assert_eq!(
            fetch(index, 4, |_| Ok(Response::builder()
                .status(403)
                .body(Body::builder().data(vec![]))
                .unwrap())),
            Err(HTTP)
        );
    }

    #[test]
    fn mock_release_follows_only_approved_redirects() {
        let asset = url("https://github.com/team/plugins/releases/download/v1/plugin.zip").unwrap();
        let signed = "https://release-assets.githubusercontent.com/path?sig=test";
        assert!(url(signed).is_err());
        let mut calls = 0;
        let result = fetch(asset.clone(), 4, |u| {
            calls += 1;
            if calls == 1 {
                assert_eq!(u, &asset);
                Ok(Response::builder()
                    .status(302)
                    .header(LOCATION, signed)
                    .body(Body::builder().data(vec![]))
                    .unwrap())
            } else {
                assert_eq!(u.as_str(), signed);
                Ok(Response::new(Body::builder().data(b"ZIP".to_vec())))
            }
        });
        assert_eq!(result.unwrap(), b"ZIP");
        assert_eq!(calls, 2);
        for to in [
            "http://github.com/x",
            "//example.org/a",
            "https://127.0.0.1/x",
            "https://github.com/other?token=x",
        ] {
            assert_eq!(redirect(&asset, to), Err(REDIRECT));
        }
        assert_eq!(
            fetch(asset, 8, |_| Ok(Response::builder()
                .status(302)
                .header(LOCATION, "/loop")
                .body(Body::builder().data(vec![]))
                .unwrap())),
            Err(REDIRECT)
        );
    }
}
