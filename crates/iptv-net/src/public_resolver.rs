//! DNS policy for content-supplied URLs. Return the vetted socket addresses to
//! reqwest directly: validating then resolving again would allow DNS rebinding.
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::{io, net::SocketAddr};

#[derive(Debug, Default)]
pub struct PublicResolver;

fn checked(addresses: Vec<SocketAddr>) -> io::Result<Addrs> {
    if addresses.is_empty()
        || addresses
            .iter()
            .any(|a| !iptv_providers::content_url::public_ip(a.ip()))
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "content host resolved to a non-public address",
        ));
    }
    Ok(Box::new(addresses.into_iter()))
}
impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            #[cfg(feature = "test-support")]
            hermetic::refuse_reserved(name.as_str())?;
            let addresses = tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            checked(addresses).map_err(Into::into)
        })
    }
}

/// `builder` for a client that resolves through the host, as reqwest does by
/// default. Test builds (`test-support`) install [`hermetic::SystemResolver`]
/// instead; production builds return `builder` unchanged.
pub(crate) fn system_dns(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    #[cfg(feature = "test-support")]
    return builder.dns_resolver(std::sync::Arc::new(hermetic::SystemResolver));
    #[cfg(not(feature = "test-support"))]
    builder
}

/// Hermetic name resolution for test builds. Fixtures name their fake
/// providers under the reserved `.test` top-level domain (RFC 6761), which
/// never resolves. Asking the host's resolver anyway makes a test wait on
/// that resolver: a slow or unreachable one held playback past the harness's
/// waits (#496). Such names fail here at once, as NXDOMAIN would; every
/// other name resolves as in production.
#[cfg(feature = "test-support")]
mod hermetic {
    use reqwest::dns::{Addrs, Name, Resolve, Resolving};
    use std::io;

    /// Whether `name` is `test` or under it, ignoring case and a final dot.
    pub(super) fn reserved(name: &str) -> bool {
        let name = name.strip_suffix('.').unwrap_or(name).as_bytes();
        name.eq_ignore_ascii_case(b"test")
            || name.len() > 5 && name[name.len() - 5..].eq_ignore_ascii_case(b".test")
    }

    pub(super) fn refuse_reserved(name: &str) -> io::Result<()> {
        if reserved(name) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "test-support: names under .test never resolve",
            ));
        }
        Ok(())
    }

    /// The host's resolver, as reqwest's default, but hermetic for `.test`.
    #[derive(Debug, Default)]
    pub(super) struct SystemResolver;

    impl Resolve for SystemResolver {
        fn resolve(&self, name: Name) -> Resolving {
            Box::pin(async move {
                refuse_reserved(name.as_str())?;
                let addresses: Vec<_> =
                    tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
                let addresses: Addrs = Box::new(addresses.into_iter());
                Ok(addresses)
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "test-support")]
    #[test]
    fn test_builds_never_ask_the_host_for_reserved_test_names() {
        for name in ["test", "example.test", "portal.EXAMPLE.Test", "a.b.test."] {
            assert!(hermetic::reserved(name), "{name}");
            let error = hermetic::refuse_reserved(name).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        }
        for name in [
            "localhost",
            "example.com",
            "contest",
            "test.example",
            "attest",
            "x.tests",
        ] {
            assert!(!hermetic::reserved(name), "{name}");
            assert!(hermetic::refuse_reserved(name).is_ok(), "{name}");
        }
    }
    #[test]
    fn all_dns_answers_are_checked_before_returning_a_pinned_set() {
        assert!(
            checked(vec![
                "8.8.8.8:0".parse().unwrap(),
                "127.0.0.1:0".parse().unwrap()
            ])
            .is_err()
        );
        assert!(checked(vec!["[::ffff:10.0.0.1]:0".parse().unwrap()]).is_err());
        let mut addresses = checked(vec!["8.8.8.8:0".parse().unwrap()]).unwrap();
        assert_eq!(addresses.next().unwrap(), "8.8.8.8:0".parse().unwrap());
        assert!(addresses.next().is_none());
    }
}
