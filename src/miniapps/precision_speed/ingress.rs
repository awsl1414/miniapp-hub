use std::net::{IpAddr, SocketAddr};

use axum::http::HeaderMap;

const SOURCE_HEADER: &str = "x-precision-speed-client-ip";

#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum IngressMode {
    #[default]
    Unknown,
    Direct,
    Proxy,
}

pub(crate) enum Ingress {
    Unknown,
    Direct,
    Proxy(Vec<IpAddr>),
}

impl Ingress {
    pub(crate) fn source(&self, peer: Option<SocketAddr>, headers: &HeaderMap) -> Option<IpAddr> {
        let peer = peer?.ip().to_canonical();
        let address = match self {
            Self::Unknown => return None,
            Self::Direct => peer,
            Self::Proxy(trusted) if trusted.contains(&peer) => {
                let mut values = headers.get_all(SOURCE_HEADER).iter();
                let value = values.next()?.to_str().ok()?;
                if values.next().is_some() {
                    return None;
                }
                value.parse::<IpAddr>().ok()?.to_canonical()
            }
            Self::Proxy(_) => return None,
        };
        public(address).then_some(address)
    }
}

fn public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            let [a, b, c, _] = address.octets();
            !matches!(
                (a, b, c),
                (0 | 10 | 127 | 224..=255, _, _)
                    | (100, 64..=127, _)
                    | (169, 254, _)
                    | (172, 16..=31, _)
                    | (192, 0, 0 | 2)
                    | (192, 88, 99)
                    | (192, 168, _)
                    | (198, 18 | 19, _)
                    | (198, 51, 100)
                    | (203, 0, 113)
            )
        }
        IpAddr::V6(address) => {
            let [a, b, ..] = address.segments();
            matches!(a, 0x2000..=0x3fff)
                && !matches!((a, b), (0x2001, 0..=0x01ff | 0x0db8) | (0x2002 | 0x3fff, _))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_transport_or_the_exact_proxy_can_provide_public_dual_stack_addresses() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "9.9.9.9".parse().unwrap());
        headers.insert("forwarded", "for=8.8.8.8".parse().unwrap());
        let source = |mode: &Ingress, peer: &str, headers: &HeaderMap| {
            mode.source(Some(peer.parse().unwrap()), headers)
        };
        for (peer, expected) in [
            ("8.8.4.4:123", "8.8.4.4"),
            ("[2400:3200::1]:123", "2400:3200::1"),
            ("[::ffff:8.8.4.4]:123", "8.8.4.4"),
        ] {
            assert_eq!(
                source(&Ingress::Direct, peer, &headers),
                Some(expected.parse().unwrap())
            );
            assert_eq!(source(&Ingress::Unknown, peer, &headers), None);
        }
        let proxy = Ingress::Proxy(vec!["127.0.0.1".parse().unwrap(), "::1".parse().unwrap()]);
        for (peer, value) in [("127.0.0.1:123", "8.8.4.4"), ("[::1]:123", "2400:3200::1")] {
            headers.insert(SOURCE_HEADER, value.parse().unwrap());
            assert_eq!(source(&proxy, peer, &headers), Some(value.parse().unwrap()));
            assert_eq!(source(&proxy, "127.0.0.2:123", &headers), None);
            assert_eq!(source(&Ingress::Direct, peer, &headers), None);
        }
        for bad in [
            "127.0.0.1",
            "::ffff:10.0.0.1",
            "100.64.0.3",
            "2001:db8::1",
            "fe80::1",
            "8.8.8.8, 9.9.9.9",
            "8.8.8.8:30",
            "garbage",
        ] {
            headers.insert(SOURCE_HEADER, bad.parse().unwrap());
            assert_eq!(source(&proxy, "127.0.0.1:123", &headers), None);
        }
        headers.insert(SOURCE_HEADER, "8.8.4.4".parse().unwrap());
        headers.append(SOURCE_HEADER, "9.9.9.9".parse().unwrap());
        assert_eq!(source(&proxy, "127.0.0.1:123", &headers), None);
        assert_eq!(proxy.source(None, &headers), None);
    }
}
