use std::{fs, net::IpAddr, path::Path, sync::mpsc, time::Duration};

use sha2::{Digest, Sha256};
use tempfile::TempDir;

use super::*;

const DATA_START: usize = 256 + 512 * 1024;
const RECORDS: &str =
    include_str!("../../../../tests/fixtures/precision_speed/ip_region/records.tsv");
const TEST_BUDGET: Duration = Duration::from_secs(2);
const V4: &str = "203.0.113.15";
const V6: &str = "2001:db8::ff";
const V4_FILE: &str = "ip2region_v4.xdb";
const V6_FILE: &str = "ip2region_v6.xdb";

fn ip(value: &str) -> IpAddr {
    value.parse().unwrap()
}

fn fixture(version: &str, family: u16) -> Vec<u8> {
    let mut file = vec![0; DATA_START];
    file[..4].copy_from_slice(&[3, 0, 1, 0]);
    file[16..20].copy_from_slice(&[family as u8, 0, 4, 0]);
    let mut segments = vec![];
    for fields in RECORDS
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
    {
        if fields[0] != version || fields[1].parse::<u16>().unwrap() != family {
            continue;
        }
        let first = ip(fields[2]);
        let last = ip(fields[3]);
        let mut segment = vec![];
        for ip in [first, last] {
            match ip {
                IpAddr::V4(v4) => segment.extend(u32::from(v4).to_le_bytes()),
                IpAddr::V6(v6) => segment.extend(v6.octets()),
            }
        }
        segment.extend((fields[4].len() as u16).to_le_bytes());
        segment.extend((file.len() as u32).to_le_bytes());
        file.extend(fields[4].as_bytes());
        let octets = match first {
            IpAddr::V4(v4) => [v4.octets()[0], v4.octets()[1]],
            IpAddr::V6(v6) => [v6.octets()[0], v6.octets()[1]],
        };
        segments.push((u16::from_be_bytes(octets), segment));
    }
    let start = file.len();
    let mut end = start;
    for (bucket, segment) in segments {
        let offset = 256 + usize::from(bucket) * 8;
        end = file.len();
        if file[offset..offset + 4] == [0; 4] {
            file[offset..offset + 4].copy_from_slice(&(end as u32).to_le_bytes());
        }
        file[offset + 4..offset + 8].copy_from_slice(&(end as u32).to_le_bytes());
        file.extend(segment);
    }
    file[8..12].copy_from_slice(&(start as u32).to_le_bytes());
    file[12..16].copy_from_slice(&(end as u32).to_le_bytes());
    file
}

fn install(directory: &Path, version: &str) -> XdbChecksums {
    let [ipv4, ipv6] = [4, 6].map(|family| fixture(version, family));
    fs::write(directory.join(V4_FILE), &ipv4).unwrap();
    fs::write(directory.join(V6_FILE), &ipv6).unwrap();
    XdbChecksums {
        ipv4: Sha256::digest(ipv4).into(),
        ipv6: Sha256::digest(ipv6).into(),
    }
}

#[test]
fn fixture_hashes_are_reproducible() {
    for (version, family, expected) in [
        (
            "v1",
            4,
            "c8790fd5dbdc6054a30c4ebbb8ad0afd49cc6b21720b4eebfd1af9310cc4269b",
        ),
        (
            "v1",
            6,
            "92bea2e3bfefc78d126ccd120e4ea40ca265a0371ede81769c66e7d0ae12cd4a",
        ),
        (
            "v2",
            4,
            "d43163391dac2af5f36bbb962523168b8aec2ff95a1b49f818e6cf6231087ff3",
        ),
        (
            "v2",
            6,
            "5175d8c4a437c454a13d283756a95742cd945a37ca3276d217d340887eda3e90",
        ),
    ] {
        let actual: [u8; 32] = Sha256::digest(fixture(version, family)).into();
        let expected: [u8; 32] =
            std::array::from_fn(|i| u8::from_str_radix(&expected[i * 2..i * 2 + 2], 16).unwrap());
        assert_eq!(actual, expected);
    }
}

#[tokio::test]
async fn reads_both_families_and_normalizes_only_mainland_records() {
    let directory = TempDir::new().unwrap();
    let sums = install(directory.path(), "v1");
    let lookup = OfflineRegionLookup::new(TEST_BUDGET);
    assert_eq!(lookup.lookup(ip(V4)).await, None);
    lookup.reload(directory.path(), sums).await.unwrap();
    let v4 = RegionHint {
        province: Some("广东".into()),
        city: Some("深圳".into()),
        operator: Some(Operator::Telecom),
    };
    assert_eq!(lookup.lookup(ip(V4)).await, Some(v4.clone()));
    assert_eq!(lookup.lookup(ip("::ffff:203.0.113.15")).await, Some(v4));
    assert_eq!(
        lookup.lookup(ip(V6)).await,
        Some(RegionHint {
            province: Some("上海".into()),
            city: Some("上海".into()),
            operator: Some(Operator::Unicom),
        })
    );
    assert_eq!(
        lookup.lookup(ip("203.0.113.65")).await,
        Some(RegionHint {
            province: Some("广西".into()),
            ..RegionHint::default()
        })
    );
    for unknown in [
        "203.0.113.33",
        "203.0.113.130",
        "2001:db8::100",
        "2001:db8::200",
        "2001:db8:1::",
        "192.0.2.15",
    ] {
        assert_eq!(lookup.lookup(ip(unknown)).await, None, "{unknown}");
    }
}

#[tokio::test]
async fn missing_or_corrupt_files_never_replace_a_complete_pair() {
    let directory = TempDir::new().unwrap();
    let lookup = OfflineRegionLookup::new(TEST_BUDGET);
    for file in [V4_FILE, V6_FILE] {
        let original = install(directory.path(), "v1");
        fs::remove_file(directory.path().join(file)).unwrap();
        assert!(
            matches!(lookup.reload(directory.path(), original).await, Err(LoadError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound)
        );
        assert_eq!(lookup.lookup(ip(V4)).await, None);
        assert_eq!(lookup.lookup(ip(V6)).await, None);
    }
    let v6_path = directory.path().join(V6_FILE);
    let original = install(directory.path(), "v1");
    lookup.reload(directory.path(), original).await.unwrap();
    let old_v4 = lookup.lookup(ip(V4)).await.unwrap();
    let old_v6 = lookup.lookup(ip(V6)).await.unwrap();

    let update = install(directory.path(), "v2");
    assert!(matches!(
        lookup
            .reload(
                directory.path(),
                XdbChecksums {
                    ipv4: update.ipv4,
                    ipv6: original.ipv6
                }
            )
            .await,
        Err(LoadError::Checksum(V6_FILE))
    ));
    fs::remove_file(&v6_path).unwrap();
    assert!(
        matches!(lookup.reload(directory.path(), update).await, Err(LoadError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound)
    );
    assert_eq!(lookup.lookup(ip(V4)).await, Some(old_v4.clone()));
    assert_eq!(lookup.lookup(ip(V6)).await, Some(old_v6.clone()));

    let mut bad = fixture("v2", 6);
    bad[16] = 4;
    fs::write(&v6_path, &bad).unwrap();
    assert!(matches!(
        lookup
            .reload(
                directory.path(),
                XdbChecksums {
                    ipv4: update.ipv4,
                    ipv6: Sha256::digest(&bad).into()
                }
            )
            .await,
        Err(LoadError::Format(V6_FILE))
    ));
    bad.truncate(DATA_START);
    fs::write(&v6_path, &bad).unwrap();
    assert!(matches!(
        lookup
            .reload(
                directory.path(),
                XdbChecksums {
                    ipv4: update.ipv4,
                    ipv6: Sha256::digest(&bad).into()
                }
            )
            .await,
        Err(LoadError::Format(V6_FILE))
    ));
    assert_eq!(lookup.lookup(ip(V4)).await, Some(old_v4));
    assert_eq!(lookup.lookup(ip(V6)).await, Some(old_v6));

    let update = install(directory.path(), "v2");
    let previous = lookup.active.read().unwrap().clone().unwrap();
    lookup.reload(directory.path(), update).await.unwrap();
    assert_eq!(
        lookup.lookup(ip(V4)).await.unwrap().operator,
        Some(Operator::Mobile)
    );
    assert_eq!(
        lookup.lookup(ip(V6)).await,
        Some(RegionHint {
            province: Some("新疆".into()),
            city: Some("阿里".into()),
            operator: Some(Operator::Broadnet),
        })
    );
    assert_eq!(
        previous.search(ip(V4)).unwrap().operator,
        Some(Operator::Telecom)
    );
    assert_eq!(
        previous.search(ip(V6)).unwrap().operator,
        Some(Operator::Unicom)
    );
}

#[test]
fn normalization_rejects_unknown_and_non_mainland_values() {
    for (short, full) in [
        ("福建", " 福建省 "),
        ("重庆", "重庆市"),
        ("内蒙古", "内蒙古自治区"),
    ] {
        assert_eq!(normalize_province(short), normalize_province(full));
    }
    assert_eq!(normalize_city(" 深圳市 "), normalize_city("深圳"));
    assert_eq!(normalize_city("阿里地区"), normalize_city("阿里"));
    assert_eq!(Operator::from_name("CMCC"), Operator::from_name("中国移动"));
    assert_eq!(Operator::from_name("中国联通"), Operator::from_name("联通"));
    assert_eq!(Operator::from_name("某某宽带"), None);
    for record in [
        "",
        "中国|0||未知|CN",
        "0|0|0|0|Reserved",
        "中国|0|澳门|联通|CN",
        "中国|台湾省|0|0|TW",
        "中国|广东省|深圳市|电信",
        "中国|广东省|深圳市|电信|CN|extra",
    ] {
        assert_eq!(mainland_hint(record), None, "{record}");
    }
}

#[tokio::test]
async fn exhausted_budget_returns_no_hint_and_keeps_inflight_work_bounded() {
    let lookup = OfflineRegionLookup::new(Duration::ZERO);
    assert_eq!(
        lookup
            .bounded_lookup(|| panic!("zero budget must not spawn a worker"))
            .await,
        None
    );
    let lookup = OfflineRegionLookup::new(Duration::from_millis(500));
    let _busy = Arc::clone(&lookup.search_slots)
        .try_acquire_many_owned((SEARCH_SLOTS - 1) as u32)
        .unwrap();
    let (release, wait) = mpsc::channel();
    let (started, began) = tokio::sync::oneshot::channel();
    let search = lookup.bounded_lookup(move || {
        started.send(()).unwrap();
        wait.recv().ok()?;
        Some(RegionHint::default())
    });
    let (result, started) = tokio::join!(search, began);
    started.unwrap();
    assert_eq!(result, None);
    assert_eq!(lookup.search_slots.available_permits(), 0);
    assert_eq!(
        lookup
            .bounded_lookup(|| panic!("busy workers must not queue another lookup"))
            .await,
        None
    );
    release.send(()).unwrap();
}

#[tokio::test]
#[ignore = "需要手册中固定的两个上游构件；不会联网或下载"]
async fn verified_community_artifacts_are_compatible() {
    let directory = std::env::var_os("PRECISION_SPEED_XDB_DIR").expect("PRECISION_SPEED_XDB_DIR");
    let lookup = OfflineRegionLookup::new(TEST_BUDGET);
    lookup.reload(directory, COMMUNITY_V3_19_0).await.unwrap();
    let v4 = lookup.lookup(ip("1.1.2.1")).await.unwrap();
    assert_eq!(v4.province.as_deref(), Some("福建"));
    assert_eq!(v4.city.as_deref(), Some("福州"));
    assert_eq!(v4.operator, None);
    let v6 = lookup.lookup(ip("240e:3b7:3273:51d0::")).await.unwrap();
    assert_eq!(v6.province.as_deref(), Some("广东"));
    assert_eq!(v6.city.as_deref(), Some("深圳"));
    assert_eq!(v6.operator, Some(Operator::Telecom));
    assert_eq!(lookup.lookup(ip("2001:db8::1")).await, None);
}
