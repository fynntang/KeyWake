//! Network-free URL checks shared by plugin metadata and the market transport.
//! DNS answers are also checked by the resolver when establishing a connection.
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use url::{Host, Url};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Feedback {
    pub page: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
}

impl Feedback {
    pub fn valid(&self) -> bool {
        self.normalized().is_some()
    }

    /// Store and show the same canonical address that receives the report.
    pub fn normalized(&self) -> Option<Self> {
        fn address(value: &str) -> Option<String> {
            if value.len() > 2048 || value.trim() != value {
                return None;
            }
            let url = public_https_url(value)?;
            url.query().is_none().then(|| url.to_string())
        }
        Some(Self {
            page: address(&self.page)?,
            endpoint: match &self.endpoint {
                Some(value) => Some(address(value)?),
                None => None,
            },
        })
    }
}

pub fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            !v.is_private()
                && !v.is_loopback()
                && !v.is_link_local()
                && !v.is_documentation()
                && !matches!(
                    v.octets(),
                    [0 | 224..=255, ..]
                        | [100, 64..=127, ..]
                        | [192, 0, 0, _]
                        | [192, 88, 99, _]
                        | [198, 18..=19, ..]
                )
        }
        // Global unicast only. Exclude special-use, documentation and 6to4 networks.
        IpAddr::V6(v) => {
            matches!(v.segments()[0], 0x2000..=0x3fff)
                && !matches!(
                    v.segments(),
                    [0x2001, 0..=0x1ff | 0xdb8, ..] | [0x2002, ..] | [0x3fff, 0..=0xfff, ..]
                )
        }
    }
}

/// Restrict scheme, credentials, host and fragment. Each caller also sets its
/// query policy: only GitHub's redirect to a signed asset may retain a query.
pub fn public_https_url(input: &str) -> Option<Url> {
    if !input
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
        || input.contains('\\')
        || input.chars().any(char::is_control)
        || input[8..]
            .split('/')
            .next()
            .is_none_or(|s| s.is_empty() || s.contains('@'))
    {
        return None;
    }
    let url = Url::parse(input).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.port() == Some(0)
    {
        return None;
    }
    let allowed = match url.host()? {
        Host::Domain(name) => {
            let name = name.trim_end_matches('.');
            name.contains('.')
                && !matches!(
                    name.rsplit('.').next(),
                    Some(
                        "local"
                            | "localhost"
                            | "localdomain"
                            | "home"
                            | "lan"
                            | "internal"
                            | "arpa"
                            | "onion"
                    )
                )
        }
        Host::Ipv4(v) => public_ip(v.into()),
        Host::Ipv6(v) => public_ip(v.into()),
    };
    allowed.then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feedback_targets_are_public_https_only_and_canonicalized() {
        let valid = Feedback {
            page: "https://EXAMPLE.org".into(),
            endpoint: Some("https://reports.example.org:443/issues".into()),
        };
        let normalized = valid.normalized().unwrap();
        assert_eq!(normalized.page, "https://example.org/");
        assert_eq!(
            normalized.endpoint.as_deref(),
            Some("https://reports.example.org/issues")
        );
        for value in [
            "http://example.org/",
            "https://user@example.org/",
            "https://@example.org/",
            "https://example.org/?secret",
            "https://example.org/#test",
            "https://localhost/",
            "https://192.168.0.7/",
            "https://127.1/",
            "https://[::1]/",
            "https://[::ffff:127.0.0.1]/",
            "https://service.internal/",
            "https://example.org\\@bad.test/",
            " https://example.org/",
        ] {
            assert!(
                !Feedback {
                    page: value.into(),
                    ..valid.clone()
                }
                .valid(),
                "{value}"
            );
            assert!(
                !Feedback {
                    endpoint: Some(value.into()),
                    ..valid.clone()
                }
                .valid(),
                "{value}"
            );
        }
        assert!(
            Feedback {
                endpoint: None,
                ..valid
            }
            .valid()
        );
    }
}
