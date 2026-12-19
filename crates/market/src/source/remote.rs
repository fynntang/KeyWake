mod proxy;
use super::{ADDRESS, LIMIT};
use keywake_catalog::public_ip as public;
use std::time::{Duration, Instant};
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

pub(super) fn read(url: Url, limit: usize) -> Result<Vec<u8>, &'static str> {
    let now = Instant::now();
    let Some(p) = proxy::for_release(&url) else {
        return download(public_agent(), url, limit, now + Duration::from_secs(30));
    };
    // Retry a dropped proxy connection once, using another validated address
    // when possible. Never fall back to direct access or retry bad packages.
    let deadline = now + Duration::from_secs(90);
    let cfg = config(Some(p));
    match download(proxy::agent(cfg.clone(), 0), url.clone(), limit, deadline) {
        Err(NETWORK) if Instant::now() < deadline => {
            download(proxy::agent(cfg, 1), url, limit, deadline)
        }
        result => result,
    }
}

fn download(
    agent: Agent,
    url: Url,
    limit: usize,
    deadline: Instant,
) -> Result<Vec<u8>, &'static str> {
    fetch(url, limit, |u| {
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

fn fetch(
    mut url: Url,
    limit: usize,
    mut get: impl FnMut(&Url) -> Result<Response<Body>, Error>,
) -> Result<Vec<u8>, &'static str> {
    for hop in 0..=3 {
        let mut response = get(&url).map_err(|_| NETWORK)?;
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
                if response
                    .headers()
                    .get(CONTENT_LENGTH)
                    .and_then(|h| h.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok())
                    .is_some_and(|n| n > limit as u64)
                {
                    return Err(LIMIT);
                }
                return response
                    .body_mut()
                    .with_config()
                    .limit(limit as u64)
                    .read_to_vec()
                    .map_err(|e| {
                        if matches!(e, Error::BodyExceedsLimit(_)) {
                            LIMIT
                        } else {
                            NETWORK
                        }
                    });
            }
            _ => return Err(HTTP),
        }
    }
    Err(REDIRECT)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "network: downloads the published KeyWake scratchpad, never runs it"]
    fn published_archive() {
        let link = std::env::var("KEYWAKE_TEST_URL").unwrap();
        let expected = std::env::var("KEYWAKE_TEST_SHA").unwrap();
        let target = url(&link).unwrap();
        assert!(proxy::for_release(&target).is_some(), "No local proxy");
        let data = read(target, crate::store::PACKAGE_LIMIT).unwrap();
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
