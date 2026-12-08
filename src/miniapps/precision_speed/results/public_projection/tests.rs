use serde_json::{Value, json};

use super::*;

const NOW: u64 = 1_796_083_200_000;
const COMPLETED: u64 = NOW - 1_000;
const APP_A: &str = "00000000-0000-4000-8000-000000000001";
const APP_B: &str = "00000000-0000-4000-8000-000000000002";
const NODE: &str = "fixture-site-a";
const METHOD: &str = "fixture-method-a";

fn app(id: &str) -> AppId {
    AppId::new(Uuid::parse_str(id).unwrap()).unwrap()
}

fn id(sequence: u64) -> Uuid {
    Uuid::from_u128(0xd100_0000_0000_4000_8000_0000_0000_0000 + u128::from(sequence))
}

fn summary(node: &str, method: &str, completed: u64, download: u64, upload: u64) -> Summary {
    serde_json::from_value(json!({
        "nodeId": node, "methodId": method, "completedAtMs": completed,
        "downloadBps": download, "uploadBps": upload, "latencyMs": 28,
    }))
    .unwrap()
}

fn target() -> Summary {
    let facts: Value = serde_json::from_str(include_str!("../fixture.json")).unwrap();
    serde_json::from_value(facts["score"]["summary"].clone()).unwrap()
}

fn publication(seq: u64, summary: &Summary) -> PublicationFact<'_> {
    PublicationFact {
        app: app(APP_A),
        publication_id: id(seq),
        state: PublicationState::Confirmed(ConfirmedPublication {
            summary,
            node_label: "合成节点",
            published_at_ms: NOW,
            retained_until_ms: COMPLETED + 2 * PUBLIC_WINDOW_MS,
        }),
    }
}

fn snapshot<'a>(now: u64, publications: &'a [PublicationFact<'a>]) -> PublicSnapshot<'a> {
    PublicSnapshot {
        app: app(APP_A),
        as_of: TransactionTime::new(now, NOW).unwrap(),
        publications,
    }
}

fn comparison_snapshot<'a>(
    now: u64,
    publications: &'a [PublicationFact<'a>],
    exclusion: SameRoundExclusion,
) -> ComparisonSnapshot<'a> {
    ComparisonSnapshot {
        public: snapshot(now, publications),
        registration: Some(ComparisonRegistration {
            app: app(APP_A),
            node_id: NODE,
            method_id: METHOD,
            max_download_bps: 1_000_000_000,
            max_upload_bps: 1_000_000_000,
            max_latency_ms: 6_000,
        }),
        exclusion,
    }
}

fn compare_at(
    now: u64,
    target: &Summary,
    rows: &[PublicationFact<'_>],
    exclusion: SameRoundExclusion,
) -> Result<Comparison, ReadError> {
    compare(
        app(APP_A),
        target,
        Ok(comparison_snapshot(now, rows, exclusion)),
    )
}

#[test]
fn s08_download_bps_leads_then_completion_then_publication() {
    let order = |rows: &[PublicationFact<'_>]| {
        ordered_items(app(APP_A), Ok(snapshot(NOW, rows)))
            .unwrap()
            .iter()
            .map(|item| item.order_key().3)
            .collect::<Vec<_>>()
    };
    // 下行速率定序：完成得早但下行快的那行先出现，上行高的慢行不因为上行而靠前。
    let faster_older = summary(NODE, METHOD, COMPLETED, 900_000_000, 1_000_000);
    let slower_newer = summary(NODE, METHOD, COMPLETED + 500, 100_000_000, 900_000_000);
    let mut rows = [publication(1, &slower_newer), publication(2, &faster_older)];
    assert_eq!(order(&rows), [id(2), id(1)]);
    rows.reverse();
    assert_eq!(order(&rows), [id(2), id(1)]);

    // 下行相同时才退回完成时间倒序，再同才比公开时间，最后用公开 ID 兜底。
    let same_speed = summary(NODE, METHOD, COMPLETED, 900_000_000, 1_000_000);
    let newer_completion = summary(NODE, METHOD, COMPLETED + 1, 900_000_000, 1_000_000);
    let mut earlier_publish = publication(5, &same_speed);
    let PublicationState::Confirmed(ref mut confirmed) = earlier_publish.state else {
        unreachable!()
    };
    confirmed.published_at_ms -= 1;
    let rows = [
        publication(4, &same_speed),
        publication(3, &newer_completion),
        earlier_publish,
        publication(6, &same_speed),
    ];
    assert_eq!(order(&rows), [id(3), id(6), id(4), id(5)]);
}

#[test]
fn s04_public_item_is_minimal_and_order_is_deterministic() {
    let target = target();
    let recent = summary(NODE, METHOD, COMPLETED + 1, 10_000_000, 4_000_000);
    let mut earlier_publish = publication(9, &target);
    let PublicationState::Confirmed(ref mut confirmed) = earlier_publish.state else {
        unreachable!()
    };
    confirmed.published_at_ms -= 1;
    let mut foreign = publication(10, &recent);
    foreign.app = app(APP_B);
    let mut rows = [
        publication(3, &target),
        publication(1, &recent),
        earlier_publish,
        publication(2, &target),
        foreign,
    ];
    let order = |rows: &[PublicationFact<'_>]| {
        ordered_items(app(APP_A), Ok(snapshot(NOW, rows)))
            .unwrap()
            .iter()
            .map(|item| item.order_key().3)
            .collect::<Vec<_>>()
    };
    assert_eq!(order(&rows), [id(1), id(3), id(2), id(9)]);
    let items = ordered_items(app(APP_A), Ok(snapshot(NOW, &rows))).unwrap();
    assert_eq!(
        serde_json::to_value(&items[1]).unwrap(),
        json!({
            "publicationId": id(3), "methodId": METHOD,
            "completedAtMs": COMPLETED, "downloadBps": 10_000_000, "uploadBps": 4_000_000,
            "latencyMs": 28, "publishedAtMs": NOW, "expiresAtMs": COMPLETED + 604_800_000,
            "source": "userShare",
        })
    );
    rows.reverse();
    assert_eq!(order(&rows), [id(1), id(3), id(2), id(9)]);
}

#[test]
fn s05_19_20_ties_scope_and_explicit_same_round_exclusion() {
    let target = target();
    let download_lower = summary(NODE, METHOD, COMPLETED, 9_000_000, 4_000_000);
    let upload_lower = summary(NODE, METHOD, COMPLETED, 10_000_000, 3_000_000);
    let wrong_node = summary("fixture-site-b", METHOD, COMPLETED, 1, 1);
    let wrong_method = summary(NODE, "fixture-method-b", COMPLETED, 1, 1);
    let mut other_app = publication(21, &download_lower);
    other_app.app = app(APP_B);
    let mut rows: Vec<_> = (1..=20)
        .map(|n| {
            publication(
                n,
                if n <= 12 {
                    &download_lower
                } else {
                    &upload_lower
                },
            )
        })
        .collect();
    let twentieth = rows.pop().unwrap();
    rows.extend([
        other_app,
        publication(22, &wrong_node),
        publication(23, &wrong_method),
    ]);
    let compare = |rows: &[PublicationFact<'_>], exclusion| {
        let result = compare_at(NOW, &target, rows, exclusion).unwrap();
        serde_json::to_value(result).unwrap()
    };
    let expected = |count, download: Value, upload: Value| {
        json!({
            "asOfMs": NOW, "sampleCount": count,
            "downloadPercentile": download, "uploadPercentile": upload,
        })
    };
    assert_eq!(
        compare(&rows, SameRoundExclusion::ConfirmedNoCurrentSample),
        expected(19, Value::Null, Value::Null)
    );
    rows.push(twentieth);
    assert_eq!(
        compare(&rows, SameRoundExclusion::ConfirmedNoCurrentSample),
        expected(20, json!(60), json!(40))
    );

    rows.extend([publication(24, &target), publication(25, &target)]);
    assert_eq!(
        compare(&rows, SameRoundExclusion::CurrentSample(id(24))),
        expected(21, json!(57), json!(38))
    );
    rows.pop();
    assert_eq!(
        compare(&rows, SameRoundExclusion::CurrentSample(id(24))),
        expected(20, json!(60), json!(40))
    );
    assert_eq!(
        compare_at(NOW, &target, &rows, SameRoundExclusion::Unresolved),
        Err(ReadError::Unavailable)
    );
    assert_eq!(
        compare_at(NOW, &target, &rows, SameRoundExclusion::InvalidKey),
        Err(ReadError::InvalidComparison)
    );
    for wrong_id in [id(1), id(21), id(22), id(99)] {
        assert_eq!(
            compare_at(
                NOW,
                &target,
                &rows,
                SameRoundExclusion::CurrentSample(wrong_id)
            ),
            Err(ReadError::Unavailable)
        );
    }
}

#[test]
fn s04_s05_public_deadline_private_retention_and_inactive_states() {
    let target = target();
    let expired = summary(NODE, METHOD, COMPLETED - PUBLIC_WINDOW_MS + 2_000, 1, 1);
    let publication_deadline = NOW + 1_000;
    let retention_deadline = NOW + 500;
    let mut retained = publication(1, &target);
    let PublicationState::Confirmed(ref mut confirmed) = retained.state else {
        unreachable!()
    };
    confirmed.retained_until_ms = retention_deadline;
    let rows = [
        retained,
        publication(2, &expired),
        PublicationFact {
            state: PublicationState::Withdrawn,
            ..publication(3, &target)
        },
        PublicationFact {
            state: PublicationState::PrivateDeleted,
            ..publication(4, &target)
        },
        PublicationFact {
            state: PublicationState::QualificationEnded,
            ..publication(5, &target)
        },
    ];
    for (now, count) in [
        (retention_deadline - 1, 2),
        (retention_deadline, 1),
        (publication_deadline - 1, 1),
        (publication_deadline, 0),
    ] {
        assert_eq!(
            ordered_items(app(APP_A), Ok(snapshot(now, &rows)))
                .unwrap()
                .len(),
            count
        );
        let compared = compare_at(
            now,
            &target,
            &rows,
            SameRoundExclusion::ConfirmedNoCurrentSample,
        )
        .unwrap();
        assert_eq!(compared.sample_count, count as u64);
    }
    assert_eq!(
        compare_at(
            publication_deadline,
            &expired,
            &rows,
            SameRoundExclusion::ConfirmedNoCurrentSample
        ),
        Err(ReadError::InvalidComparison)
    );
    for id in [id(1), id(3), id(4), id(5)] {
        assert_eq!(
            compare_at(
                retention_deadline,
                &target,
                &rows,
                SameRoundExclusion::CurrentSample(id)
            ),
            Err(ReadError::Unavailable)
        );
    }
}

#[test]
fn dependency_failure_and_inconsistent_facts_are_not_empty_success() {
    let target = target();
    let a = app(APP_A);
    assert!(ordered_items(a, Ok(snapshot(NOW, &[]))).unwrap().is_empty());
    assert_eq!(
        ordered_items(a, Err(ReadError::Unavailable)).err(),
        Some(ReadError::Unavailable)
    );
    assert_eq!(
        compare(a, &target, Err(ReadError::Unavailable)),
        Err(ReadError::Unavailable)
    );
    assert_eq!(
        compare_at(
            NOW,
            &target,
            &[],
            SameRoundExclusion::ConfirmedNoCurrentSample
        )
        .unwrap()
        .sample_count,
        0
    );

    let rows = [publication(1, &target), publication(1, &target)];
    assert_eq!(
        ordered_items(a, Ok(snapshot(NOW, &rows))).err(),
        Some(ReadError::Unavailable)
    );
    assert_eq!(
        compare_at(
            NOW,
            &target,
            &rows,
            SameRoundExclusion::ConfirmedNoCurrentSample
        ),
        Err(ReadError::Unavailable)
    );
    assert_eq!(
        ordered_items(app(APP_B), Ok(snapshot(NOW, &[]))).err(),
        Some(ReadError::Unavailable)
    );
    let mut future_publication = publication(2, &target);
    let PublicationState::Confirmed(ref mut confirmed) = future_publication.state else {
        unreachable!()
    };
    confirmed.published_at_ms = NOW + 1;
    assert_eq!(
        ordered_items(a, Ok(snapshot(NOW, &[future_publication]))).err(),
        Some(ReadError::Unavailable)
    );
}

#[test]
fn s05_uses_independent_comparison_registration_and_bounds() {
    let a = app(APP_A);
    let target = target();
    let data = || comparison_snapshot(NOW, &[], SameRoundExclusion::ConfirmedNoCurrentSample);
    let mut state = data();
    state.registration = None;
    assert_eq!(
        compare(a, &target, Ok(state)),
        Err(ReadError::InvalidComparison)
    );
    let mut state = data();
    state.registration.as_mut().unwrap().app = app(APP_B);
    assert_eq!(compare(a, &target, Ok(state)), Err(ReadError::Unavailable));
    for (completed, download, upload) in [
        (NOW + 1, 1, 1),
        (COMPLETED, 1_000_000_001, 1),
        (COMPLETED, 1, 1_000_000_001),
    ] {
        let out_of_bounds = summary(NODE, METHOD, completed, download, upload);
        assert_eq!(
            compare(a, &out_of_bounds, Ok(data())),
            Err(ReadError::InvalidComparison)
        );
    }
}
