use std::net::{IpAddr, SocketAddr};

use axum::http::HeaderMap;

const SOURCE_HEADER: &str = "x-precision-speed-client-ip";

#[derive(Clone, Copy, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum IngressMode {
    #[default]
    Unknown,
    Direct,
    Proxy,
}

#[derive(Default)]
pub(crate) struct Ingress(Policy);

#[derive(Default)]
enum Policy {
    #[default]
    Unknown,
    Direct,
    Proxy(Vec<IpAddr>),
}

pub(crate) struct InvalidIngress;

impl Ingress {
    pub(crate) fn validate(mode: IngressMode, proxies: &[IpAddr]) -> Result<Self, InvalidIngress> {
        let policy = match mode {
            IngressMode::Unknown if proxies.is_empty() => Policy::Unknown,
            IngressMode::Direct if proxies.is_empty() => Policy::Direct,
            IngressMode::Proxy if !proxies.is_empty() => {
                let proxies: Vec<_> = proxies.iter().map(IpAddr::to_canonical).collect();
                if proxies
                    .iter()
                    .any(|ip| ip.is_unspecified() || ip.is_multicast())
                {
                    return Err(InvalidIngress);
                }
                Policy::Proxy(proxies)
            }
            _ => return Err(InvalidIngress),
        };
        Ok(Self(policy))
    }

    pub(crate) fn is_unknown(&self) -> bool {
        matches!(self.0, Policy::Unknown)
    }

    pub(crate) fn source(&self, peer: Option<SocketAddr>, headers: &HeaderMap) -> Option<IpAddr> {
        let peer = peer?.ip().to_canonical();
        let address = match &self.0 {
            Policy::Unknown => return None,
            Policy::Direct => peer,
            Policy::Proxy(trusted) if trusted.contains(&peer) => {
                let mut values = headers.get_all(SOURCE_HEADER).iter();
                let value = values.next()?.to_str().ok()?;
                if values.next().is_some() {
                    return None;
                }
                value.parse::<IpAddr>().ok()?.to_canonical()
            }
            Policy::Proxy(_) => return None,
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
                    | (192, 31, 196)
                    | (192, 52, 193)
                    | (192, 88, 99)
                    | (192, 175, 48)
                    | (192, 168, _)
                    | (198, 18 | 19, _)
                    | (198, 51, 100)
                    | (203, 0, 113)
            )
        }
        IpAddr::V6(address) => {
            let [a, b, c, ..] = address.segments();
            // 文档前缀为 3fff::/20；产品保守拒绝整个 3fff::/16，不承诺放行其余地址。
            matches!(a, 0x2000..=0x3fff)
                && !matches!(
                    (a, b, c),
                    (0x2001, 0..=0x01ff | 0x0db8, _)
                        | (0x2002 | 0x3fff, _, _)
                        | (0x2620, 0x4f, 0x8000)
                )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(mode: IngressMode, proxies: &[IpAddr]) -> Ingress {
        Ingress::validate(mode, proxies).ok().unwrap()
    }

    #[test]
    fn only_transport_or_the_exact_proxy_can_provide_public_dual_stack_addresses() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "9.9.9.9".parse().unwrap());
        headers.insert("forwarded", "for=8.8.8.8".parse().unwrap());
        let source = |mode: &Ingress, peer: &str, headers: &HeaderMap| {
            mode.source(Some(peer.parse().unwrap()), headers)
        };
        let direct = policy(IngressMode::Direct, &[]);
        let unknown = Ingress::default();
        headers.insert(SOURCE_HEADER, "1.1.1.1".parse().unwrap());
        for (peer, expected) in [
            ("8.8.4.4:123", "8.8.4.4"),
            ("[2400:3200::1]:123", "2400:3200::1"),
            ("[::ffff:8.8.4.4]:123", "8.8.4.4"),
        ] {
            assert_eq!(
                source(&direct, peer, &headers),
                Some(expected.parse().unwrap())
            );
            assert_eq!(source(&unknown, peer, &headers), None);
        }
        let proxy = policy(
            IngressMode::Proxy,
            &["::ffff:127.0.0.1".parse().unwrap(), "::1".parse().unwrap()],
        );
        headers.remove(SOURCE_HEADER);
        assert_eq!(source(&proxy, "127.0.0.1:123", &headers), None);
        for (peer, value, expected) in [
            ("127.0.0.1:123", "8.8.4.4", "8.8.4.4"),
            ("[::1]:123", "2400:3200::1", "2400:3200::1"),
            ("[::ffff:127.0.0.1]:123", "::ffff:8.8.4.4", "8.8.4.4"),
        ] {
            headers.insert(SOURCE_HEADER, value.parse().unwrap());
            assert_eq!(
                source(&proxy, peer, &headers),
                Some(expected.parse().unwrap())
            );
            assert_eq!(source(&proxy, "127.0.0.2:123", &headers), None);
            assert_eq!(source(&proxy, "8.8.8.8:123", &headers), None);
            assert_eq!(source(&direct, peer, &headers), None);
        }
        for bad in [
            "127.0.0.1",
            "::ffff:10.0.0.1",
            "100.64.0.3",
            "2001:db8::1",
            "fe80::1",
            "8.8.8.8, 9.9.9.9",
            "8.8.8.8:30",
            "[2400:3200::1]",
            "[2400:3200::1]:30",
            "2400:3200::1%en0",
            " 8.8.8.8",
            "8.8.8.8 ",
            "",
            "garbage",
        ] {
            headers.insert(SOURCE_HEADER, bad.parse().unwrap());
            assert_eq!(source(&proxy, "127.0.0.1:123", &headers), None);
        }
        headers.insert(
            SOURCE_HEADER,
            axum::http::HeaderValue::from_bytes(&[0xff]).unwrap(),
        );
        assert_eq!(source(&proxy, "127.0.0.1:123", &headers), None);
        for second in ["8.8.4.4", "9.9.9.9"] {
            headers.insert(SOURCE_HEADER, "8.8.4.4".parse().unwrap());
            headers.append(SOURCE_HEADER, second.parse().unwrap());
            assert_eq!(source(&proxy, "127.0.0.1:123", &headers), None);
        }
        assert_eq!(proxy.source(None, &headers), None);
        assert_eq!(direct.source(None, &headers), None);
    }

    #[test]
    fn invalid_ingress_configuration_cannot_construct_a_policy() {
        assert!(Ingress::validate(IngressMode::Proxy, &[]).is_err());
        for mode in [IngressMode::Unknown, IngressMode::Direct] {
            assert!(Ingress::validate(mode, &["127.0.0.1".parse().unwrap()]).is_err());
        }
        for invalid in [
            "0.0.0.0",
            "::",
            "::ffff:0.0.0.0",
            "224.0.0.1",
            "ff02::1",
            "::ffff:224.0.0.1",
        ] {
            assert!(
                Ingress::validate(
                    IngressMode::Proxy,
                    &["127.0.0.1".parse().unwrap(), invalid.parse().unwrap()]
                )
                .is_err()
            );
        }
    }

    #[test]
    fn both_ingress_modes_apply_the_same_public_unicast_policy() {
        let direct = policy(IngressMode::Direct, &[]);
        let proxy = policy(IngressMode::Proxy, &["127.0.0.1".parse().unwrap()]);
        let peer = Some("127.0.0.1:123".parse().unwrap());
        let mut headers = HeaderMap::new();
        for (accepted, literals) in [
            (
                false,
                &[
                    "0.1.2.3",
                    "10.0.0.1",
                    "127.0.0.1",
                    "169.254.1.1",
                    "172.16.0.0",
                    "172.31.255.255",
                    "192.168.0.1",
                    "100.64.0.0",
                    "100.127.255.255",
                    "192.0.0.9",
                    "192.0.2.1",
                    "192.88.99.1",
                    "192.31.196.0",
                    "192.31.196.255",
                    "192.52.193.1",
                    "192.175.48.1",
                    "198.18.0.1",
                    "198.51.100.1",
                    "203.0.113.1",
                    "224.0.0.1",
                    "240.0.0.1",
                    "255.255.255.255",
                    "::ffff:10.0.0.1",
                    "::ffff:192.31.196.1",
                    "::",
                    "::1",
                    "fc00::1",
                    "fe80::1",
                    "fec0::1",
                    "ff02::1",
                    "::8.8.4.4",
                    "64:ff9b::808:404",
                    "2001:1ff:ffff::1",
                    "2001:db8::1",
                    "2002::1",
                    "2620:4f:8000::1",
                    "2620:4f:8000:ffff::1",
                    "3fff:fff::1",
                    "3fff:1000::1",
                    "4000::1",
                ][..],
            ),
            (
                true,
                &[
                    "100.63.255.255",
                    "100.128.0.0",
                    "172.15.255.255",
                    "172.32.0.0",
                    "192.31.195.255",
                    "192.31.197.0",
                    "192.52.192.255",
                    "192.52.194.0",
                    "192.175.47.255",
                    "192.175.49.0",
                    "8.8.4.4",
                    "::ffff:8.8.4.4",
                    "2001:200::1",
                    "2400:3200::1",
                    "2620:4f:7fff::1",
                    "2620:4f:8001::1",
                ][..],
            ),
        ] {
            for &literal in literals {
                let ip = literal.parse::<IpAddr>().unwrap();
                let expected = accepted.then_some(ip.to_canonical());
                headers.insert(SOURCE_HEADER, literal.parse().unwrap());
                assert_eq!(
                    direct.source(Some(SocketAddr::new(ip, 123)), &headers),
                    expected,
                    "{literal}"
                );
                assert_eq!(proxy.source(peer, &headers), expected, "{literal}");
            }
        }
    }
}
