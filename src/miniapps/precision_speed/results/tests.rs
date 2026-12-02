use sea_orm::prelude::Uuid;
use serde::Deserialize;
use serde_json::Value;

use crate::platform::applications::AppId;

use super::{preference::*, records::*, scope::*, summary::Summary};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SaveBody {
    summary: Summary,
}

struct Fixture {
    json: Value,
    scope: Scope,
    other_app: AppId,
    credential: CredentialFacts,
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
        Self {
            scope,
            other_app: app("b"),
            credential: CredentialFacts {
                scope,
                expires_at_ms: now + ms("guestTtlMs"),
                revoked: false,
            },
            policy: ReportingPolicy {
                retention_ms: ms("retentionMs"),
                max_future_skew_ms: ms("maxFutureSkewMs"),
                max_submit_age_ms: ms("maxSubmitAgeMs"),
                max_readings: ["maxDownloadBps", "maxUploadBps", "maxLatencyMs"]
                    .map(|k| policy[k].as_u64().unwrap()),
            },
            // 没有登记表后，方法口径版本直接取摘要中的 methodId。
            method_revision: rev(score["summary"]["methodId"].as_str().unwrap()),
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

    fn context<'a>(
        &'a self,
        actor: &'a CurrentActor<'a>,
        ms: u64,
        reporting_enabled: bool,
    ) -> SaveContext<'a> {
        SaveContext {
            now: time(ms),
            actor,
            reporting_enabled,
            policy: &self.policy,
        }
    }

    fn context_with<'a>(
        &'a self,
        actor: &'a CurrentActor<'a>,
        ms: u64,
        policy: &'a ReportingPolicy,
    ) -> SaveContext<'a> {
        SaveContext {
            now: time(ms),
            actor,
            reporting_enabled: true,
            policy,
        }
    }

    fn input(&self) -> SaveInput<'_> {
        SaveInput {
            round: self.round,
            summary: &self.body.summary,
        }
    }

    fn key(&self) -> SaveKey {
        SaveKey {
            origin: self.scope,
            round: self.round,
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
    // 旧合同字段不再声明：带 consentRevision 的请求必须报错，不能静默忽略。
    assert!(
        serde_json::from_str::<SaveBody>(
            r#"{"summary":{"nodeId":"a","methodId":"m","completedAtMs":1000,"downloadBps":1,"uploadBps":1,"latencyMs":1},"consentRevision":"x"}"#
        )
        .is_err()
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
fn s01_default_reporting_proposes_private_save_without_consent() {
    for account in [false, true] {
        let mut f = Fixture::new();
        if account {
            f.scope.subject = Subject::Account(Uuid::from_u128(2));
            f.credential.scope = f.scope;
        }
        let actor = f.actor(f.now);
        let ctx = f.context(&actor, f.now, true);
        let SaveDecision::Propose(plan) = ctx
            .decide_save(&f.input(), SaveSlot::Vacant(f.key()))
            .unwrap()
        else {
            panic!("应当只产生私存计划")
        };
        assert_eq!(plan.digest, f.body.summary.digest());
        assert_eq!(plan.method_revision, f.method_revision);
        assert_eq!(plan.retained_until_ms, f.now + f.policy.retention_ms);
    }
}

#[test]
fn s01_disabled_reporting_writes_nothing() {
    let f = Fixture::new();
    let actor = f.actor(f.now);
    let ctx = f.context(&actor, f.now, false);
    assert_eq!(
        ctx.decide_save(&f.input(), SaveSlot::Vacant(f.key())),
        Ok(SaveDecision::Disabled)
    );
}

#[test]
fn s01_rejects_out_of_policy_rounds_and_equal_deadlines() {
    let f = Fixture::new();
    let check = |ms| {
        let actor = f.actor(ms);
        f.context(&actor, ms, true)
            .decide_save(&f.input(), SaveSlot::Vacant(f.key()))
            .map(|_| ())
    };
    let submit_until = f.body.summary.completed_at_ms() + f.policy.max_submit_age_ms;
    assert_eq!(check(submit_until - 1), Ok(()));
    assert_eq!(check(submit_until), Err(Denial::Ineligible));
    let completed = f.body.summary.completed_at_ms();
    assert!(TransactionTime::new(completed - 1, 0).is_ok());
    assert!(matches!(
        TransactionTime::new(f.now - 1, f.now),
        Err(Denial::Unavailable)
    ));
}

#[test]
fn s01_completion_must_fit_future_skew() {
    let f = Fixture::new();
    let check = |completed, policy: &ReportingPolicy| {
        let mut value = f.json["score"]["summary"].clone();
        value["completedAtMs"] = serde_json::json!(completed);
        let summary = serde_json::from_value(value).unwrap();
        let actor = f.actor(f.now);
        f.context_with(&actor, f.now, policy)
            .decide_save(
                &SaveInput {
                    summary: &summary,
                    ..f.input()
                },
                SaveSlot::Vacant(f.key()),
            )
            .map(|decision| match decision {
                SaveDecision::Propose(plan) => plan.replay_until_ms,
                _ => panic!("未产生私存计划"),
            })
    };
    let policy = ReportingPolicy {
        max_future_skew_ms: 100,
        ..f.policy
    };
    assert_eq!(
        check(f.now + 100, &policy),
        Ok((f.now + 100) + f.policy.max_submit_age_ms)
    );
    assert_eq!(check(f.now + 101, &policy), Err(Denial::Ineligible));
}

#[test]
fn s02_only_original_action_is_replayable() {
    let f = Fixture::new();
    let record = f.record();
    let original = f.original(&record);
    let actor = f.actor(f.now);
    let ctx = f.context(&actor, f.now, true);
    assert_eq!(
        ctx.decide_save(&f.input(), SaveSlot::Applied(&original)),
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
            SaveSlot::Applied(&original)
        ),
        Err(Denial::Conflict)
    );
    for slot in [SaveSlot::Unresolved, SaveSlot::Tombstone] {
        assert_eq!(
            ctx.decide_save(&f.input(), slot),
            Ok(SaveDecision::Unresolved)
        );
    }
    assert_eq!(
        ctx.receipt(f.key(), SaveSlot::Vacant(f.key())),
        ReceiptView::Unresolved
    );
    let actor = f.actor(original.receipt_until_ms);
    assert_eq!(
        f.context(&actor, original.receipt_until_ms, true)
            .receipt(f.key(), SaveSlot::Applied(&original)),
        ReceiptView::Unresolved
    );
    let actor = f.actor(original.replay_until_ms);
    let ctx = f.context(&actor, original.replay_until_ms, true);
    assert_eq!(
        ctx.receipt(f.key(), SaveSlot::Applied(&original)),
        ReceiptView::OriginalEffect
    );
    assert_eq!(
        ctx.decide_save(&f.input(), SaveSlot::Applied(&original)),
        Ok(SaveDecision::Unresolved)
    );
}

#[test]
fn s02_disabled_toggle_does_not_hide_existing_round() {
    let f = Fixture::new();
    let record = f.record();
    let original = f.original(&record);
    let actor = f.actor(f.now);
    let ctx = f.context(&actor, f.now, false);
    // 同轮重放仍取回原效果；关闭开关只拦新轮。
    assert_eq!(
        ctx.decide_save(&f.input(), SaveSlot::Applied(&original)),
        Ok(SaveDecision::ReturnOriginal(ReceiptView::OriginalEffect))
    );
    assert_eq!(
        ctx.receipt(f.key(), SaveSlot::Applied(&original)),
        ReceiptView::OriginalEffect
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
    let ctx = f.context(&actor, f.now, true);
    assert_eq!(
        ctx.receipt(f.key(), SaveSlot::Applied(&original)),
        ReceiptView::Unresolved
    );
    assert_eq!(
        ctx.decide_save(&f.input(), SaveSlot::Applied(&original)),
        Ok(SaveDecision::Unresolved)
    );
}

#[test]
fn s02_redacts_after_claim_delete_or_retention_boundary() {
    let f = Fixture::new();
    let actor = f.actor(f.now);
    let ctx = f.context(&actor, f.now, true);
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
fn s03_reporting_toggle_defaults_on_and_is_idempotent() {
    let f = Fixture::new();
    let actor = f.actor(f.now);
    let preference = default_preference(f.scope);
    assert!(preference.enabled);
    let key = Uuid::new_v4();
    assert_eq!(
        preference.decide_change(&actor, key, false, time(f.now)),
        Ok(PreferenceDecision::Propose { enabled: false })
    );
    let original = ReportingPreference {
        scope: f.scope,
        enabled: false,
        last_action: Some(PreferenceAction {
            key,
            enabled: false,
        }),
    };
    assert_eq!(
        original.decide_change(&actor, key, false, time(f.now)),
        Ok(PreferenceDecision::ReturnOriginal { enabled: false })
    );
    assert_eq!(
        original.decide_change(&actor, key, true, time(f.now)),
        Err(Denial::Conflict)
    );
    let other = ReportingPreference {
        scope: Scope {
            subject: Subject::Account(Uuid::from_u128(3)),
            ..f.scope
        },
        ..original
    };
    assert_eq!(
        other.decide_change(&actor, key, true, time(f.now)),
        Err(Denial::NotFound)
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
