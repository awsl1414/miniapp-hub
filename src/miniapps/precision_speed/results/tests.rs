use sea_orm::prelude::Uuid;
use serde::Deserialize;
use serde_json::Value;

use crate::platform::applications::AppId;

use super::{records::*, scope::*, summary::Summary};
use crate::miniapps::precision_speed::results::production::SaveIntent;

/// 控制器 `SaveBody` 的镜像：字段与 serde 属性保持一致，才能验证严格拒绝。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SaveBody {
    summary: Summary,
    #[serde(default)]
    intent: SaveIntent,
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

/// 提交窗与重放窗现在都等于保留期，窗边界晚于游客凭证的有效期；
/// 断言窗边界时按同主体、顺延有效期的凭证取样，其余事实不变。
fn credential_through(scope: Scope, expires_at_ms: u64) -> CredentialFacts {
    CredentialFacts {
        scope,
        expires_at_ms,
        revoked: false,
    }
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
                max_readings: ["maxDownloadBps", "maxUploadBps", "maxLatencyMs"]
                    .map(|k| policy[k].as_u64().unwrap()),
                download_source: "direct",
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

    fn context<'a>(&'a self, actor: &'a CurrentActor<'a>, ms: u64) -> SaveContext<'a> {
        SaveContext {
            now: time(ms),
            actor,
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
            replay_until_ms: self.body.summary.completed_at_ms() + self.policy.retention_ms,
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
        let ctx = f.context(&actor, f.now);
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
fn s01_rejects_out_of_policy_rounds_and_equal_deadlines() {
    let f = Fixture::new();
    let submit_until = f.body.summary.completed_at_ms() + f.policy.retention_ms;
    // 提交窗就是保留期，窗边界晚于游客凭证有效期；断言边界时顺延凭证有效期。
    let credential = credential_through(f.scope, submit_until + 1);
    let check = |ms| {
        let actor =
            CurrentActor::verify(&credential, f.scope.deployment, f.scope.app, time(ms)).unwrap();
        f.context(&actor, ms)
            .decide_save(&f.input(), SaveSlot::Vacant(f.key()))
            .map(|_| ())
    };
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
        Ok((f.now + 100) + f.policy.retention_ms)
    );
    assert_eq!(check(f.now + 101, &policy), Err(Denial::Ineligible));
}

/// 读数上限只管保存时的数值政策，不随提交窗变化；边界值本身合格，多一就拒。
#[test]
fn s01_rejects_readings_above_the_configured_caps() {
    let f = Fixture::new();
    let policy = ReportingPolicy {
        retention_ms: f.policy.retention_ms,
        max_future_skew_ms: f.policy.max_future_skew_ms,
        max_readings: [8_000_000_000, 800_000_000, 6_000],
        download_source: f.policy.download_source,
    };
    let check = |download: u64, upload: u64| {
        let mut value = f.json["score"]["summary"].clone();
        value["downloadBps"] = serde_json::json!(download);
        value["uploadBps"] = serde_json::json!(upload);
        let summary: Summary = serde_json::from_value(value).unwrap();
        let actor = f.actor(f.now);
        f.context_with(&actor, f.now, &policy)
            .decide_save(
                &SaveInput {
                    summary: &summary,
                    ..f.input()
                },
                SaveSlot::Vacant(f.key()),
            )
            .map(|_| ())
    };
    assert_eq!(check(8_000_000_000, 800_000_000), Ok(()));
    assert_eq!(check(8_000_000_001, 800_000_000), Err(Denial::Ineligible));
    assert_eq!(check(8_000_000_000, 800_000_001), Err(Denial::Ineligible));
}

#[test]
fn s02_only_original_action_is_replayable() {
    let f = Fixture::new();
    let record = f.record();
    let original = f.original(&record);
    let actor = f.actor(f.now);
    let ctx = f.context(&actor, f.now);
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
        f.context(&actor, original.receipt_until_ms)
            .receipt(f.key(), SaveSlot::Applied(&original)),
        ReceiptView::Unresolved
    );
    // 重放窗跟随提交窗（等于保留期），比回执窗长；回执窗一关就不再返回原效果，
    // 重放窗到期后同轮保存也不再重放。
    let replay_until = original.replay_until_ms;
    let credential = credential_through(f.scope, replay_until + 1);
    let actor = CurrentActor::verify(
        &credential,
        f.scope.deployment,
        f.scope.app,
        time(replay_until),
    )
    .unwrap();
    let ctx = f.context(&actor, replay_until);
    assert_eq!(
        ctx.decide_save(&f.input(), SaveSlot::Applied(&original)),
        Ok(SaveDecision::Unresolved)
    );
}

#[test]
fn s02_existing_round_replays_without_rechecking_policy() {
    let f = Fixture::new();
    let record = f.record();
    let original = f.original(&record);
    let actor = f.actor(f.now);
    let ctx = f.context(&actor, f.now);
    // 同轮重放取回原效果：重放不重跑数值政策，部署侧关停也只拦新轮。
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
    let ctx = f.context(&actor, f.now);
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

#[test]
fn s07_intent_defaults_to_auto_and_unknown_values_are_rejected() {
    let f = Fixture::new();
    let summary = f.json["score"]["summary"].clone();
    let parse = |intent: Option<&str>| {
        let mut body = serde_json::json!({ "summary": summary.clone() });
        if let Some(intent) = intent {
            body["intent"] = serde_json::json!(intent);
        }
        serde_json::from_value::<SaveBody>(body)
    };
    assert_eq!(parse(None).unwrap().intent, SaveIntent::Auto);
    assert_eq!(parse(Some("auto")).unwrap().intent, SaveIntent::Auto);
    assert_eq!(
        parse(Some("explicit")).unwrap().intent,
        SaveIntent::Explicit
    );
    // 未知取值由 serde 拒绝，控制器再把它归到 `intent` 字段上。
    assert!(parse(Some("bogus")).is_err());
    assert!(parse(Some("")).is_err());
}

/// 榜单游标形状随排序口径变过：旧令牌只差一个 `downloadBps`，必须整条判无效而不是补默认值。
/// 补默认值会让调用方拿旧位置在新排序里“续翻”，既不报错也不会命中正确的下一页。
#[test]
fn s08_leaderboard_cursor_in_the_previous_shape_is_rejected() {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as BASE64};

    use super::production::LeaderboardCursor;
    use super::production::{Failure, decode_leaderboard_cursor, encode_leaderboard_cursor};

    let id = Uuid::new_v4();
    let legacy = BASE64.encode(
        serde_json::json!({
            "scope": "leaderboard",
            "after": {"completedAtMs": 1_700_000_000_000u64, "publishedAtMs": 1_700_000_001_000u64,
                "publicationId": id},
        })
        .to_string(),
    );
    assert_eq!(
        decode_leaderboard_cursor(&legacy),
        Err(Failure::InvalidInput)
    );

    // 新形状必须能原样往返，否则翻页会静默退化成一页。
    let current = LeaderboardCursor {
        download_bps: 900_000_000,
        completed_at_ms: 1_700_000_000_000,
        published_at_ms: 1_700_000_001_000,
        publication_id: id,
    };
    let token = encode_leaderboard_cursor(current).unwrap();
    assert_eq!(decode_leaderboard_cursor(&token), Ok(current));
}
