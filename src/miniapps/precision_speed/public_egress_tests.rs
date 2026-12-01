use std::time::Duration;

use sea_orm::prelude::Uuid;

use super::*;
use crate::{
    miniapps::precision_speed::ingress::IngressMode,
    platform::{applications::Binding, query::KeyReason},
};

fn binding(id: u128, key: &str) -> Binding {
    Binding::new(
        AppId::new(Uuid::from_u128(id)).unwrap(),
        key.into(),
        format!("wx-{key}"),
    )
    .unwrap()
}

fn fixture(settings: PublicEgressSettings, ingress: Ingress) -> (PublicEgress, [AppId; 5]) {
    let product = Some(Product::PrecisionSpeed);
    let apps = [
        (binding(1, "speed-a"), true, product),
        (binding(2, "speed-b"), true, product),
        (binding(3, "platform-only"), true, None),
        (binding(4, "speed-disabled"), false, product),
    ];
    let products = ProductBindings::register(&apps).unwrap();
    let [a, b, platform, disabled] = apps.map(|(binding, ..)| binding.id());
    let unknown = AppId::new(Uuid::from_u128(5)).unwrap();
    let ids = [a, b, platform, disabled, unknown];
    (
        PublicEgress::new(settings, Arc::new(ingress), &products, ids),
        ids,
    )
}

fn settings(enabled: bool, limit: u32) -> PublicEgressSettings {
    PublicEgressSettings {
        enabled,
        requests_per_minute: NonZeroU32::new(limit).unwrap(),
    }
}

fn issue(key: &str) -> KeyIssue {
    KeyIssue::new(key, KeyReason::Unknown)
}

#[test]
fn only_bound_apps_get_slots_and_query_syntax_precedes_semantics_and_quota() {
    use PublicEgressError::*;

    let (runtime, [a, b, platform, disabled, unknown]) =
        fixture(settings(true, 1), Ingress::default());
    let now = Instant::now();
    let no_source = || panic!("拒绝请求不应读取来源");
    let no_clock = || panic!("应用或查询不合法时不应读取配额时钟");
    assert_eq!(runtime.apps.len(), 2);
    for app in [platform, disabled, unknown] {
        assert_eq!(
            runtime.read_at(app, Some("bad"), no_source, no_clock),
            Err(NotFound)
        );
    }
    let invalid_queries = [
        ("x", BadRequest),
        ("&", BadRequest),
        ("x=y&", BadRequest),
        ("x=y&&z=v", BadRequest),
        ("x=%", BadRequest),
        ("x=%0", BadRequest),
        ("x=%ZZ", BadRequest),
        ("%FF=x", BadRequest),
        ("x=%C0%AF", BadRequest),
        ("x=y&later=%ED%A0%80", BadRequest),
        ("ipAddress=8.8.4.4", InvalidInput(vec![issue("ipAddress")])),
        (
            "use_ip_hint=true&_wx_redirect=manual",
            InvalidInput(vec![issue("use_ip_hint"), issue("_wx_redirect")]),
        ),
        ("a=&a=value", InvalidInput(vec![issue("a"), issue("a")])),
        ("=", InvalidInput(vec![issue("")])),
        (
            "plus=+&encoded=%E4%B8%AD%26%3D",
            InvalidInput(vec![issue("plus"), issue("encoded")]),
        ),
    ];
    for (raw, expected) in invalid_queries {
        assert_eq!(
            runtime.read_at(a, Some(raw), no_source, no_clock),
            Err(expected),
            "{raw}"
        );
    }
    let ip = "8.8.4.4".parse().unwrap();
    assert_eq!(runtime.read_at(a, None, || Some(ip), || now), Ok(ip));
    assert_eq!(runtime.read_at(b, Some(""), || Some(ip), || now), Ok(ip));
    assert_eq!(
        runtime.read_at(a, Some("bad"), no_source, no_clock),
        Err(BadRequest)
    );
    assert_eq!(
        runtime.read_at(a, Some("x=y"), no_source, no_clock),
        Err(InvalidInput(vec![issue("x")]))
    );
    assert_eq!(
        runtime.read_at(a, None, no_source, || now),
        Err(Limited(60))
    );
}

#[test]
fn defaults_close_and_unavailable_reads_count_without_sharing_app_windows() {
    use PublicEgressError::*;

    let defaults: PublicEgressSettings = serde_json::from_str("{}").unwrap();
    assert!(!defaults.enabled);
    assert_eq!(defaults.requests_per_minute.get(), 60);
    for invalid in [
        r#"{"requests_per_minute":0}"#,
        r#"{"enabled":null}"#,
        r#"{"ingress":"direct"}"#,
        r#"{"trusted_proxies":[]}"#,
    ] {
        assert!(serde_json::from_str::<PublicEgressSettings>(invalid).is_err());
    }

    let now = Instant::now();
    let no_source = || panic!("关闭或超限时不应读取来源");
    let direct = || Ingress::validate(IngressMode::Direct, &[]).ok().unwrap();
    let (disabled, [a, ..]) = fixture(defaults, direct());
    for _ in 0..60 {
        assert_eq!(
            disabled.read_at(a, None, no_source, || now),
            Err(Unavailable)
        );
    }
    assert_eq!(
        disabled.read_at(a, None, no_source, || now),
        Err(Limited(60))
    );

    let (enabled, [a, b, ..]) = fixture(settings(true, 1), direct());
    assert_eq!(enabled.read_at(a, None, || None, || now), Err(Unavailable));
    for (elapsed, remaining) in [(0, 60), (1001, 59), (59_001, 1), (59_999, 1)] {
        let time = now + Duration::from_millis(elapsed);
        assert_eq!(
            enabled.read_at(a, None, no_source, || time),
            Err(Limited(remaining))
        );
    }
    let ip = "2400:3200::1".parse().unwrap();
    let at = |millis| move || now + Duration::from_millis(millis);
    assert_eq!(enabled.read_at(b, None, || Some(ip), at(59_999)), Ok(ip));
    assert_eq!(enabled.read_at(a, None, || Some(ip), at(60_000)), Ok(ip));
    assert_eq!(
        enabled.read_at(b, None, no_source, at(60_000)),
        Err(Limited(60))
    );
    assert_eq!(
        enabled.read_at(a, None, no_source, at(60_000)),
        Err(Limited(60))
    );
}

#[test]
fn public_read_uses_only_the_validated_ingress_policy() {
    use PublicEgressError::*;

    let proxy = Ingress::validate(IngressMode::Proxy, &["127.0.0.1".parse().unwrap()])
        .ok()
        .unwrap();
    let (runtime, [a, ..]) = fixture(settings(true, 60), proxy);
    let mut headers = HeaderMap::new();
    headers.insert("x-forwarded-for", "8.8.8.8".parse().unwrap());
    let trusted = Some("127.0.0.1:123".parse().unwrap());
    assert_eq!(runtime.read(a, None, trusted, &headers), Err(Unavailable));
    for (literal, expected) in [
        ("::ffff:8.8.4.4", "8.8.4.4"),
        ("2400:3200:0:0:0:0:0:1", "2400:3200::1"),
    ] {
        headers.insert("x-precision-speed-client-ip", literal.parse().unwrap());
        assert_eq!(runtime.read(a, None, None, &headers), Err(Unavailable));
        assert_eq!(
            runtime.read(a, None, Some("127.0.0.2:123".parse().unwrap()), &headers),
            Err(Unavailable)
        );
        assert_eq!(
            runtime
                .read(a, None, trusted, &headers)
                .unwrap()
                .to_string(),
            expected
        );
    }
}

#[test]
fn failed_quota_does_not_return_a_source() {
    let (runtime, [a, ..]) = fixture(settings(true, 1), Ingress::default());
    let quota = &runtime.apps[&a];
    assert!(
        std::panic::catch_unwind(|| {
            let _held = quota.lock().unwrap();
            panic!("合成配额故障");
        })
        .is_err()
    );
    assert_eq!(
        runtime.read_at(a, None, || panic!("配额故障不应读取来源"), Instant::now),
        Err(PublicEgressError::Unavailable)
    );
}
