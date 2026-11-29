use super::{CatalogError, CatalogNode, EndpointUrls, SyncSnapshot};
use sea_orm::prelude::DateTimeUtc;

fn urls(origin: &str) -> EndpointUrls {
    EndpointUrls {
        ping_url: format!("{origin}/hello"),
        download_url: format!("{origin}/download"),
        upload_url: format!("{origin}/upload"),
    }
}

#[test]
fn protocol_needs_exact_https_paths_on_one_named_origin() {
    let valid = urls("https://node.example.invalid:8443");
    assert!(valid.supports_protocol());
    for origin in [
        "http://node.example.invalid",
        "https://198.51.100.2",
        "https://[2001:db8::1]",
        "https://0xc6336402",
        "https://user@node.example.invalid",
        "https://localhost",
        "https://node.example.invalid:",
        "https://node..invalid",
        "https://-node.example.invalid",
        "https://node.example.invalid:0",
        "https://node.example.invalid/../",
    ] {
        assert!(!urls(origin).supports_protocol(), "{origin}");
    }
    for upload_url in [
        "https://other.example.invalid:8443/upload",
        "https://node.example.invalid/upload",
        "https://node.example.invalid:8443/upload#",
        "https://node.example.invalid:8443/upload?size=1",
        "https://node.example.invalid:8443/UPLOAD",
    ] {
        assert!(
            !EndpointUrls {
                upload_url: upload_url.to_owned(),
                ..valid.clone()
            }
            .supports_protocol()
        );
    }
}

#[test]
fn fingerprint_binds_every_url_including_exact_spelling() {
    let original = urls("https://node.example.invalid");
    assert_eq!(original.fingerprint(), original.clone().fingerprint());
    assert_eq!(original.fingerprint().len(), 64);
    for changed in [
        EndpointUrls {
            ping_url: "https://NODE.example.invalid/hello".into(),
            ..original.clone()
        },
        EndpointUrls {
            download_url: "https://node.example.invalid:443/download".into(),
            ..original.clone()
        },
        EndpointUrls {
            upload_url: "https://node.example.invalid:443/upload".into(),
            ..original.clone()
        },
    ] {
        assert!(changed.supports_protocol());
        assert_ne!(original.fingerprint(), changed.fingerprint());
    }
}

#[test]
fn import_requires_nonempty_content_and_unique_ids() {
    let node = CatalogNode {
        country_code: "CN".into(),
        province: None,
        city: None,
        operator: None,
        urls: urls("http://pending.example.invalid"),
    };
    let time = DateTimeUtc::UNIX_EPOCH.fixed_offset();
    let row = ("001".to_owned(), node);
    assert!(matches!(
        SyncSnapshot::new("ref".into(), b"x", time, [row.clone(), row.clone()]),
        Err(CatalogError::DuplicateNode)
    ));
    assert!(matches!(
        SyncSnapshot::new("ref".into(), b"x", time, []),
        Err(CatalogError::InvalidSnapshot)
    ));
    assert!(matches!(
        SyncSnapshot::new("ref".into(), b"", time, [row.clone()]),
        Err(CatalogError::InvalidSnapshot)
    ));
    assert_eq!(
        SyncSnapshot::new("ref".into(), b"abc", time, [row])
            .unwrap()
            .content_sha256,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}
