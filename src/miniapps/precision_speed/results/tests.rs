use sea_orm::prelude::Uuid;
use serde::Deserialize;
use serde_json::Value;

use crate::platform::applications::AppId;

use super::{consent::*, consent_receipt::*, records::*, scope::*, summary::Summary};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SaveBody {
    summary: Summary,
    consent_revision: String,
}

struct Fixture {
    json: Value,
    scope: Scope,
    other_app: AppId,
    credential: CredentialFacts,
    consent: ReportingConsent,
    policy: ReportingPolicy,
    method_revision: Revision,
    body: SaveBody,
    round: Uuid,
    now: u64,
}

fn rev(value: &str) -> Revision {
    Revision::parse(value).unwrap()
}

fn time(ms: u64) -> TransactionTime {
    TransactionTime::new(ms, 0).unwrap()
}

impl Fixture {
    fn new() -> Self {
        let json: Value = serde_json::from_str(include_str!("fixture.json")).unwrap();
        let score = &json["score"];
        let policy = &score["fixturePolicy"];
        let ms = |key: &str| policy[key].as_u64().unwrap();
        let app = |key: &str| {
            AppId::new(json["apps"][key]["id"].as_str().unwrap().parse().unwrap()).unwrap()
        };
        let scope = Scope {
            deployment: Uuid::from_u128(1),
            app: app("a"),
            subject: Subject::Guest(Uuid::from_u128(2)),
        };
        let now = json["clockMs"].as_u64().unwrap();
        let body: SaveBody = serde_json::from_value(score["save"].clone()).unwrap();
        let notice = rev(policy["noticeVersion"].as_str().unwrap());
        Self {
            scope,
            other_app: app("b"),
            credential: CredentialFacts {
                scope,
                expires_at_ms: now + ms("guestTtlMs"),
                revoked: false,
            },
            consent: ReportingConsent {
                scope,
                generation: Generation {
                    sequence: 1,
                    revision: rev(&body.consent_revision),
                },
                state: ConsentState::Granted(Grant {
                    notice: notice.clone(),
                    granted_at_ms: ms("grantedAtMs"),
                    expires_at_ms: ms("policyEndsAtMs"),
                }),
            },
            policy: ReportingPolicy {
                notice: ApprovedNotice {
                    deployment: scope.deployment,
                    app: scope.app,
                    revision: notice,
                    ends_at_ms: ms("policyEndsAtMs"),
                },
                retention_ms: ms("retentionMs"),
                max_future_skew_ms: ms("maxFutureSkewMs"),
                max_submit_age_ms: ms("maxSubmitAgeMs"),
            },
            method_revision: rev(json["attachment"]["fact"]["methodRevision"]
                .as_str()
                .unwrap()),
            round: canonical_v4(score["roundId"].as_str().unwrap()).unwrap(),
            now,
            body,
            json,
        }
    }

    fn actor(&self, ms: u64) -> CurrentActor<'_> {
        CurrentActor::verify(
            &self.credential,
            self.scope.deployment,
            self.scope.app,
            time(ms),
        )
        .unwrap()
    }

    fn context<'a>(&'a self, actor: &'a CurrentActor<'a>, ms: u64) -> SaveContext<'a> {
        SaveContext {
            now: time(ms),
            actor,
            consent: &self.consent,
            notice: Some(&self.policy.notice),
        }
    }

    fn input(&self) -> SaveInput<'_> {
        SaveInput {
            round: self.round,
            consent_revision: &self.consent.generation.revision,
            summary: &self.body.summary,
        }
    }

    fn key(&self) -> SaveKey {
        SaveKey {
            origin: self.scope,
            round: self.round,
        }
    }

    fn registration(&self) -> ReportingRegistration<'_> {
        let (node, method) = self.body.summary.node_method();
        let policy = &self.json["score"]["fixturePolicy"];
        ReportingRegistration {
            deployment: self.scope.deployment,
            app: self.scope.app,
            node,
            method,
            method_revision: &self.method_revision,
            valid_from_ms: 0,
            ends_at_ms: self.policy.notice.ends_at_ms,
            max_readings: ["maxDownloadBps", "maxUploadBps", "maxLatencyMs"]
                .map(|k| policy[k].as_u64().unwrap()),
        }
    }

    fn record(&self) -> PrivateRecord {
        let fact = &self.json["attachment"]["fact"];
        PrivateRecord {
            owner: self.scope,
            result_id: canonical_v4(fact["resultId"].as_str().unwrap()).unwrap(),
            revision: rev(fact["revision"].as_str().unwrap()),
            summary: serde_json::from_value(fact["summary"].clone()).unwrap(),
            method_revision: self.method_revision.clone(),
            retained_until_ms: self.now + self.policy.retention_ms,
            deleted: false,
        }
    }

    fn original<'a>(&'a self, record: &'a PrivateRecord) -> OriginalSave<'a> {
        OriginalSave {
            key: self.key(),
            generation: &self.consent.generation,
            digest: self.body.summary.digest(),
            result_id: record.result_id,
            applied_at_ms: self.now,
            receipt_until_ms: self.now
                + self.json["score"]["fixturePolicy"]["receiptTtlMs"]
                    .as_u64()
                    .unwrap(),
            replay_until_ms: self.body.summary.completed_at_ms() + self.policy.max_submit_age_ms,
            current_record: Some(record),
        }
    }
}

#[test]
fn s01_normalizes_fields_without_silently_overwriting_members() {
    let f = Fixture::new();
    let summary: Summary = serde_json::from_value(f.json["score"]["summary"].clone()).unwrap();
    let reordered = serde_json::to_string_pretty(&f.json["score"]["summary"]).unwrap();
    assert_eq!(
        summary.digest(),
        serde_json::from_str::<Summary>(&reordered)
            .unwrap()
            .digest()
    );
    assert_eq!(summary, f.body.summary);
    assert!(
        serde_json::from_str::<SaveBody>(f.json["duplicateBodyText"].as_str().unwrap()).is_err()
    );
    for (name, value) in [
        ("rawIp", serde_json::json!("not-needed")),
        ("nodeId", serde_json::json!("bad/id")),
        ("uploadBps", serde_json::json!(0)),
        ("downloadBps", serde_json::json!(9_007_199_254_740_992_u64)),
        ("latencyMs", serde_json::json!(-1)),
        ("completedAtMs", serde_json::json!(1.1)),
    ] {
        let mut invalid = f.json["score"]["summary"].clone();
        invalid[name] = value;
        assert!(
            serde_json::from_value::<Summary>(invalid).is_err(),
            "{name}"
        );
    }
    assert!(canonical_v4(&f.round.to_string().to_uppercase()).is_none());
}

#[test]
fn s01_guest_and_account_default_to_private_proposal_after_current_grant() {
    for account in [false, true] {
        let mut f = Fixture::new();
        if account {
            f.scope.subject = Subject::Account(Uuid::from_u128(2));
            f.credential.scope = f.scope;
            f.consent.scope = f.scope;
        }
        let actor = f.actor(f.now);
        let ctx = f.context(&actor, f.now);
        let SaveDecision::Propose(plan) = ctx
            .decide_save(
                &f.input(),
                SaveSlot::Vacant(f.key()),
                Some((&f.policy, &f.registration())),
            )
            .unwrap()
        else {
            panic!("应当只产生私存计划")
        };
        assert_eq!(plan.digest, f.body.summary.digest());
        assert_eq!(plan.method_revision, &f.method_revision);
        assert_eq!(plan.retained_until_ms, f.now + f.policy.retention_ms);
        assert_eq!(
            ctx.decide_save(&f.input(), SaveSlot::Vacant(f.key()), None),
            Err(Denial::Unavailable)
        );
    }
}

#[test]
fn s01_explicit_consent_and_withdrawal_fence() {
    let mut f = Fixture::new();
    f.consent.state = ConsentState::NotGranted;
    let actor = f.actor(f.now);
    let ctx = f.context(&actor, f.now);
    assert_eq!(
        ctx.decide_save(&f.input(), SaveSlot::Vacant(f.key()), None),
        Err(Denial::ConsentRequired)
    );
    assert_eq!(
        f.consent.decide_change(
            &actor,
            &f.consent.generation.revision,
            ExplicitConsent::Grant(&rev("old-notice")),
            Some(&f.policy.notice),
            time(f.now)
        ),
        Err(Denial::NoticeChanged)
    );
    assert_eq!(
        f.consent.decide_change(
            &actor,
            &f.consent.generation.revision,
            ExplicitConsent::Grant(&f.policy.notice.revision),
            Some(&f.policy.notice),
            time(f.now)
        ),
        Ok(2)
    );
    assert_eq!(
        f.consent.decide_change(
            &actor,
            &rev("stale"),
            ExplicitConsent::Withdraw,
            None,
            time(f.now)
        ),
        Err(Denial::RevisionConflict)
    );
    assert_eq!(
        f.consent.decide_change(
            &actor,
            &f.consent.generation.revision,
            ExplicitConsent::Withdraw,
            None,
            time(f.now)
        ),
        Ok(2)
    );
    f.consent.state = ConsentState::Withdrawn;
    let actor = f.actor(f.now);
    let record = f.record();
    let original = f.original(&record);
    let ctx = f.context(&actor, f.now);
    assert_eq!(
        ctx.decide_save(&f.input(), SaveSlot::Applied(&original), None),
        Err(Denial::ConsentRequired)
    );
    assert_eq!(
        ctx.receipt(f.key(), SaveSlot::Applied(&original)),
        ReceiptView::Unresolved
    );
}

#[test]
fn s01_rejects_wrong_registration_and_equal_deadlines() {
    let f = Fixture::new();
    let registration = f.registration();
    let check = |ms, registration| {
        let actor = f.actor(ms);
        f.context(&actor, ms)
            .decide_save(
                &f.input(),
                SaveSlot::Vacant(f.key()),
                Some((&f.policy, &registration)),
            )
            .map(|_| ())
    };
    let submit_until = f.body.summary.completed_at_ms() + f.policy.max_submit_age_ms;
    assert_eq!(check(submit_until - 1, f.registration()), Ok(()));
    assert_eq!(
        check(submit_until, f.registration()),
        Err(Denial::Ineligible)
    );
    assert_eq!(
        check(
            f.now,
            ReportingRegistration {
                ends_at_ms: f.now,
                ..registration
            }
        ),
        Err(Denial::Ineligible)
    );
    assert_eq!(
        check(
            f.now,
            ReportingRegistration {
                app: f.other_app,
                ..registration
            }
        ),
        Err(Denial::Ineligible)
    );
    assert_eq!(
        check(
            f.now,
            ReportingRegistration {
                method: "other",
                ..registration
            }
        ),
        Err(Denial::Ineligible)
    );
    assert_eq!(
        check(
            f.now,
            ReportingRegistration {
                max_readings: [1, 1, 1],
                ..registration
            }
        ),
        Err(Denial::Ineligible)
    );
    assert_eq!(
        check(f.policy.notice.ends_at_ms, f.registration()),
        Err(Denial::ConsentRequired)
    );
    assert!(matches!(
        TransactionTime::new(f.now - 1, f.now),
        Err(Denial::Unavailable)
    ));
}

#[test]
fn s01_completion_must_fit_original_authorization_and_future_skew() {
    let mut f = Fixture::new();
    let ConsentState::Granted(grant) = &mut f.consent.state else {
        unreachable!()
    };
    grant.expires_at_ms = f.now + 1500;
    let granted_at = grant.granted_at_ms;
    let ends_at = grant.expires_at_ms;
    let actor = f.actor(f.now);
    let ctx = f.context(&actor, f.now);
    let check = |completed, policy: &ReportingPolicy| {
        let mut value = f.json["score"]["summary"].clone();
        value["completedAtMs"] = serde_json::json!(completed);
        let summary = serde_json::from_value(value).unwrap();
        ctx.decide_save(
            &SaveInput {
                summary: &summary,
                ..f.input()
            },
            SaveSlot::Vacant(f.key()),
            Some((policy, &f.registration())),
        )
        .map(|decision| match decision {
            SaveDecision::Propose(plan) => plan.replay_until_ms,
            _ => panic!("未产生私存计划"),
        })
    };
    assert_eq!(check(granted_at - 1, &f.policy), Err(Denial::Ineligible));
    assert_eq!(check(granted_at, &f.policy), Ok(ends_at));
    assert_eq!(check(ends_at, &f.policy), Err(Denial::Ineligible));
    let policy = ReportingPolicy {
        notice: ApprovedNotice {
            deployment: f.scope.deployment,
            app: f.scope.app,
            revision: f.policy.notice.revision.clone(),
            ends_at_ms: f.policy.notice.ends_at_ms,
        },
        max_future_skew_ms: 100,
        ..f.policy
    };
    assert_eq!(check(f.now + 100, &policy), Ok(ends_at));
    assert_eq!(check(f.now + 101, &policy), Err(Denial::Ineligible));
}

#[test]
fn s02_only_original_authorized_action_is_replayable() {
    let f = Fixture::new();
    let record = f.record();
    let original = f.original(&record);
    let actor = f.actor(f.now);
    let ctx = f.context(&actor, f.now);
    assert_eq!(
        ctx.decide_save(&f.input(), SaveSlot::Applied(&original), None),
        Ok(SaveDecision::ReturnOriginal(ReceiptView::OriginalEffect))
    );
    let mut summary = f.json["score"]["summary"].clone();
    summary["latencyMs"] = serde_json::json!(29);
    let different: Summary = serde_json::from_value(summary).unwrap();
    assert_eq!(
        ctx.decide_save(
            &SaveInput {
                summary: &different,
                ..f.input()
            },
            SaveSlot::Applied(&original),
            None
        ),
        Err(Denial::Conflict)
    );
    for slot in [SaveSlot::Unresolved, SaveSlot::Tombstone] {
        assert_eq!(
            ctx.decide_save(&f.input(), slot, Some((&f.policy, &f.registration()))),
            Ok(SaveDecision::Unresolved)
        );
    }
    assert_eq!(
        ctx.receipt(f.key(), SaveSlot::Vacant(f.key())),
        ReceiptView::Unresolved
    );
    let actor = f.actor(original.receipt_until_ms);
    assert_eq!(
        f.context(&actor, original.receipt_until_ms)
            .receipt(f.key(), SaveSlot::Applied(&original)),
        ReceiptView::Unresolved
    );
    let actor = f.actor(original.replay_until_ms);
    let ctx = f.context(&actor, original.replay_until_ms);
    assert_eq!(
        ctx.receipt(f.key(), SaveSlot::Applied(&original)),
        ReceiptView::OriginalEffect
    );
    assert_eq!(
        ctx.decide_save(&f.input(), SaveSlot::Applied(&original), None),
        Ok(SaveDecision::Unresolved)
    );
}

#[test]
fn s02_wrong_app_environment_and_subject_do_not_recover_original() {
    let f = Fixture::new();
    assert!(matches!(
        CurrentActor::verify(&f.credential, f.scope.deployment, f.other_app, time(f.now)),
        Err(Denial::Unauthenticated)
    ));
    assert!(matches!(
        CurrentActor::verify(&f.credential, Uuid::nil(), f.scope.app, time(f.now)),
        Err(Denial::Unauthenticated)
    ));
    assert!(matches!(
        CurrentActor::verify(
            &f.credential,
            f.scope.deployment,
            f.scope.app,
            time(f.credential.expires_at_ms)
        ),
        Err(Denial::Unauthenticated)
    ));
    let record = f.record();
    let original = f.original(&record);
    let other = CredentialFacts {
        scope: Scope {
            subject: Subject::Account(Uuid::from_u128(2)),
            ..f.scope
        },
        ..f.credential
    };
    let actor = CurrentActor::verify(&other, f.scope.deployment, f.scope.app, time(f.now)).unwrap();
    let ctx = f.context(&actor, f.now);
    assert_eq!(
        ctx.receipt(f.key(), SaveSlot::Applied(&original)),
        ReceiptView::Unresolved
    );
    assert_eq!(
        ctx.decide_save(&f.input(), SaveSlot::Applied(&original), None),
        Err(Denial::ConsentRequired)
    );
}

#[test]
fn s02_regrant_does_not_revive_the_previous_round() {
    let mut f = Fixture::new();
    let record = f.record();
    let prior = Generation {
        sequence: 1,
        revision: f.consent.generation.revision.clone(),
    };
    f.consent.generation = Generation {
        sequence: 2,
        revision: rev("fixture-regrant"),
    };
    let original = OriginalSave {
        generation: &prior,
        ..f.original(&record)
    };
    let actor = f.actor(f.now);
    let ctx = f.context(&actor, f.now);
    assert_eq!(
        ctx.receipt(f.key(), SaveSlot::Applied(&original)),
        ReceiptView::Unresolved
    );
    assert_eq!(
        ctx.decide_save(
            &f.input(),
            SaveSlot::Applied(&original),
            Some((&f.policy, &f.registration()))
        ),
        Ok(SaveDecision::Unresolved)
    );
    let stale = SaveInput {
        consent_revision: &prior.revision,
        ..f.input()
    };
    assert_eq!(
        ctx.decide_save(
            &stale,
            SaveSlot::Vacant(f.key()),
            Some((&f.policy, &f.registration()))
        ),
        Err(Denial::StaleConsent)
    );
}

#[test]
fn s02_redacts_after_claim_delete_or_retention_boundary() {
    let f = Fixture::new();
    let actor = f.actor(f.now);
    let ctx = f.context(&actor, f.now);
    let mut record = f.record();
    record.owner.subject = Subject::Account(Uuid::from_u128(4));
    assert_eq!(
        ctx.receipt(f.key(), SaveSlot::Applied(&f.original(&record))),
        ReceiptView::Redacted
    );
    record.owner = f.scope;
    record.retained_until_ms = f.now;
    assert_eq!(
        ctx.receipt(f.key(), SaveSlot::Applied(&f.original(&record))),
        ReceiptView::Redacted
    );
    record.retained_until_ms += 1;
    record.deleted = true;
    assert_eq!(
        ctx.receipt(f.key(), SaveSlot::Applied(&f.original(&record))),
        ReceiptView::Redacted
    );
}

#[test]
fn s02_withdrawal_can_be_checked_after_its_own_generation_change() {
    let mut f = Fixture::new();
    let actor =
        CurrentActor::verify(&f.credential, f.scope.deployment, f.scope.app, time(f.now)).unwrap();
    let id = canonical_v4(f.json["score"]["actionKey"].as_str().unwrap()).unwrap();
    let key = ConsentKey {
        scope: f.scope,
        action: ConsentAction::Withdraw,
        id,
    };
    let prior_revision = f.consent.generation.revision.clone();
    let expected = &prior_revision;
    let input = || ConsentInput {
        id,
        expected,
        intent: ExplicitConsent::Withdraw,
    };
    assert_eq!(
        decide_consent_action(
            &actor,
            &f.consent,
            input(),
            ConsentSlot::Vacant(key),
            None,
            time(f.now)
        ),
        Ok(ConsentDecision::Propose {
            key,
            next_generation: 2
        })
    );
    assert_eq!(
        decide_consent_action(
            &actor,
            &f.consent,
            input(),
            ConsentSlot::UnknownOrTombstone,
            None,
            time(f.now)
        ),
        Ok(ConsentDecision::Unresolved)
    );
    f.consent.state = ConsentState::Withdrawn;
    f.consent.generation = Generation {
        sequence: 2,
        revision: rev("fixture-withdrawn"),
    };
    let original = OriginalConsent {
        key,
        intent: ExplicitConsent::Withdraw,
        expected,
        after_generation: 2,
        applied_at_ms: f.now,
        lookup_until_ms: f.now + 500,
        replay_until_ms: f.now + 250,
    };
    assert!(original.visible_to(&actor, key, time(f.now)));
    assert!(!original.visible_to(&actor, key, time(f.now + 1)));
    assert!(!original.visible_to(&f.actor(f.now + 500), key, time(f.now + 500)));
    assert_eq!(
        decide_consent_action(
            &actor,
            &f.consent,
            input(),
            ConsentSlot::Applied(&original),
            None,
            time(f.now)
        ),
        Ok(ConsentDecision::ReturnOriginal)
    );
    f.consent.generation.sequence = 3;
    assert_eq!(
        decide_consent_action(
            &actor,
            &f.consent,
            input(),
            ConsentSlot::Applied(&original),
            None,
            time(f.now)
        ),
        Ok(ConsentDecision::Unresolved)
    );
}

#[test]
fn s06_attachment_depends_on_confirmed_private_version_not_board() {
    let mut f = Fixture::new();
    let mut record = f.record();
    let id = record.result_id;
    let requested = &f.json["attachment"]["request"]["attachment"];
    let expected = rev(requested["expectedRevision"].as_str().unwrap());
    assert_eq!(
        attachment(&f.actor(f.now), time(f.now), id, &expected, Some(&record)),
        Err(Denial::Unauthenticated)
    );
    f.credential.scope.subject = Subject::Account(Uuid::from_u128(4));
    let actor = f.actor(f.now);
    assert_eq!(
        attachment(&actor, time(f.now), id, &expected, Some(&record)),
        Err(Denial::NotFound)
    );
    record.owner = actor.scope();
    assert_eq!(
        attachment(&actor, time(f.now), id, &expected, None),
        Err(Denial::NotFound)
    );
    let fact = attachment(&actor, time(f.now), id, &expected, Some(&record)).unwrap();
    assert_eq!(fact.result_id, id);
    assert_eq!(fact.revision, &expected);
    assert_eq!(fact.summary, &record.summary);
    assert_eq!(fact.digest, f.body.summary.digest());
    assert_eq!(fact.method_revision, &f.method_revision);
    let board_revision = rev(f.json["attachment"]["publicationRevision"]
        .as_str()
        .unwrap());
    assert_eq!(
        attachment(&actor, time(f.now), id, &board_revision, Some(&record)),
        Err(Denial::RevisionConflict)
    );
    assert_eq!(
        attachment(&actor, time(f.now), id, &expected, Some(&record)).unwrap(),
        fact
    );
    record.owner.app = f.other_app;
    assert_eq!(
        attachment(&actor, time(f.now), id, &board_revision, Some(&record)),
        Err(Denial::NotFound)
    );
    record.owner = actor.scope();
    record.retained_until_ms = f.now;
    assert_eq!(
        attachment(&actor, time(f.now), id, &expected, Some(&record)),
        Err(Denial::NotFound)
    );
}
