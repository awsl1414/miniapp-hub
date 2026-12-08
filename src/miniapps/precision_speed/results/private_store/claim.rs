use crate::platform::{
    applications::AppId,
    auth::{AuthError, Authenticated},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

use super::*;

pub(crate) struct Secret([u8; 32]);

impl Secret {
    pub(crate) fn issue() -> Result<Self> {
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).map_err(|_| Denial::Unavailable)?;
        Ok(Self(bytes))
    }

    /// 对外只交付编码后的秘密；服务端只保存 [`Self::verifier`] 摘要，原文不落库。
    pub(crate) fn to_token(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0)
    }

    /// 客户端交回的秘密必须与签发时同一形状：32 字节 base64url 无填充。
    pub(crate) fn parse(token: &str) -> Option<Self> {
        if token.len() != 43
            || !token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            return None;
        }
        URL_SAFE_NO_PAD
            .decode(token)
            .ok()?
            .try_into()
            .ok()
            .map(Self)
    }

    pub(crate) fn verifier(&self, purpose: &[u8]) -> Vec<u8> {
        let mut hash = Sha256::new();
        hash.update(purpose);
        hash.update(self.0);
        hash.finalize().to_vec()
    }
}

pub(crate) const GUEST: &[u8] = b"precision-speed/guest/v1\0";
pub(crate) const TICKET: &[u8] = b"precision-speed/claim/v1\0";

pub(crate) async fn issue_guest(
    db: &DatabaseConnection,
    deployment: Uuid,
    app: AppId,
    expires_at_ms: u64,
) -> Result<Secret> {
    let secret = Secret::issue()?;
    db.execute_raw(sql!("INSERT INTO precision_speed_guest_credentials
        (deployment_id, app_id, guest_subject, verifier, expires_at_ms) VALUES ($1,$2,gen_random_uuid(),$3,$4)",
        deployment, app.as_uuid(), secret.verifier(GUEST), number(expires_at_ms)?)).await?;
    Ok(secret)
}

/// 游客凭证解析结果：只暴露认证需要的两个事实，不暴露行 id 或撤销状态。
pub(crate) struct Guest {
    pub(crate) subject: Uuid,
    pub(crate) expires_at_ms: u64,
}

/// 按部署、应用与秘密摘要查在世游客凭证；过期或已撤销视为不存在。
pub(crate) async fn resolve_guest(
    db: &impl ConnectionTrait,
    deployment: Uuid,
    app: AppId,
    secret: &Secret,
) -> Result<Option<Guest>> {
    let row = db
        .query_one_raw(sql!(
            "SELECT guest_subject, expires_at_ms FROM precision_speed_guest_credentials
             WHERE deployment_id=$1 AND app_id=$2 AND verifier=$3 AND NOT revoked
               AND expires_at_ms > floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
            deployment,
            app.as_uuid(),
            secret.verifier(GUEST)
        ))
        .await?;
    row.map(|row| {
        Ok(Guest {
            subject: row.try_get("", "guest_subject")?,
            expires_at_ms: ms(row.try_get("", "expires_at_ms")?)?,
        })
    })
    .transpose()
}

pub(crate) struct ClaimAuthority<'a> {
    pub(crate) deployment: Uuid,
    pub(crate) app: AppId,
    pub(crate) account: &'a Authenticated,
    pub(crate) guest: &'a Secret,
}

#[derive(FromQueryResult)]
struct GuestRow {
    id: Uuid,
    guest_subject: Uuid,
    expires_at_ms: i64,
}

#[derive(FromQueryResult)]
struct Ticket {
    id: Uuid,
    guest_credential_id: Uuid,
    origin_id: i64,
    account_id: i64,
    session_id: i64,
    result_id: Uuid,
    private_revision: Uuid,
    expires_at_ms: i64,
}

#[derive(FromQueryResult)]
struct Applied {
    ticket_id: Uuid,
    applied_at_ms: i64,
    lookup_until_ms: i64,
    applied_revision: Uuid,
    retained_until_ms: i64,
}

pub(crate) struct ClaimPolicy {
    pub(crate) ends_at_ms: u64,
    pub(crate) ticket_ttl_ms: u64,
    pub(crate) receipt_ttl_ms: u64,
}

pub(crate) enum ClaimInput<'a> {
    Preview(Uuid),
    Confirm {
        result: Uuid,
        action: Uuid,
        ticket: &'a Secret,
    },
    Receipt(Uuid),
}

impl ClaimInput<'_> {
    fn action(&self) -> Option<Uuid> {
        match self {
            Self::Preview(_) => None,
            Self::Confirm { action, .. } | Self::Receipt(action) => Some(*action),
        }
    }
}

pub(crate) struct Preview {
    pub(crate) secret: Secret,
    pub(crate) expires_at_ms: u64,
    pub(crate) record: PrivateRecord,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Receipt {
    Applied(SaveEffect),
    Redacted(u64),
    Unresolved,
}

pub(crate) enum ClaimReply {
    Preview(Preview),
    Receipt(Receipt),
}

struct LockedClaim<'a> {
    tx: &'a DatabaseTransaction,
    authority: &'a ClaimAuthority<'a>,
    guest: GuestRow,
    session_id: i64,
    origin: SubjectRow,
    account: SubjectRow,
}

impl ClaimAuthority<'_> {
    async fn lock<'a>(&'a self, tx: &'a DatabaseTransaction) -> Result<(LockedClaim<'a>, i64)> {
        if self.account.app_id() != self.app {
            return Err(Denial::Unauthenticated.into());
        }
        let app = self.app.as_uuid();
        if tx
            .query_one_raw(sql!(
                "SELECT id FROM miniapp_applications WHERE id=$1 FOR SHARE",
                app
            ))
            .await?
            .is_none()
        {
            return Err(Denial::Unauthenticated.into());
        }
        let reference = self
            .account
            .session_reference(tx)
            .await
            .map_err(|err| match err {
                AuthError::Unauthorized => StoreError::Denied(Denial::Unauthenticated),
                _ => StoreError::Denied(Denial::Unavailable),
            })?;
        let session_id = reference.row_id();
        let user = self.account.user_id();
        let locked = tx.query_one_raw(sql!("SELECT (extract(epoch FROM expires_at)*1000000)::bigint AS expires_us
            FROM miniapp_sessions WHERE id=$1 AND app_id=$2 AND user_id=$3 AND revoked_at IS NULL FOR SHARE",
            session_id, app, user)).await?.ok_or(Denial::Unauthenticated)?;
        let expires_us = locked.try_get::<i64>("", "expires_us")?;
        let guest: GuestRow = decode(tx.query_one_raw(sql!("SELECT id, guest_subject, expires_at_ms
            FROM precision_speed_guest_credentials WHERE deployment_id=$1 AND app_id=$2 AND verifier=$3 AND NOT revoked FOR SHARE",
            self.deployment, app, self.guest.verifier(GUEST))).await?.ok_or(Denial::Unauthenticated)?)?;
        let origin = lock_subject(tx, self.scope(Subject::Guest(guest.guest_subject))).await?;
        let account = lock_subject(tx, self.scope(Subject::Account(user))).await?;
        Ok((
            LockedClaim {
                tx,
                authority: self,
                guest,
                session_id,
                origin,
                account,
            },
            expires_us,
        ))
    }

    fn scope(&self, subject: Subject) -> Scope {
        Scope {
            deployment: self.deployment,
            app: self.app,
            subject,
        }
    }

    pub(crate) async fn run(
        &self,
        db: &DatabaseConnection,
        input: ClaimInput<'_>,
        policy: Option<&ClaimPolicy>,
        clock: Option<&(dyn Fn() -> i64 + Send + Sync)>,
    ) -> Result<ClaimReply> {
        let tx = db
            .begin_with_config(Some(IsolationLevel::ReadCommitted), None)
            .await?;
        let result = self.in_tx(&tx, input, policy, clock).await;
        match result {
            Ok(_) | Err(StoreError::Denied(_)) => tx.commit().await?,
            Err(_) => tx.rollback().await?,
        }
        result
    }

    async fn in_tx(
        &self,
        tx: &DatabaseTransaction,
        input: ClaimInput<'_>,
        policy: Option<&ClaimPolicy>,
        clock: Option<&(dyn Fn() -> i64 + Send + Sync)>,
    ) -> Result<ClaimReply> {
        let setup = tx.begin().await?;
        let result = self.prepare(&setup, &input, clock).await;
        let (keys, now) = match result {
            Ok(value) => {
                setup.commit().await?;
                value
            }
            Err(error) => {
                setup.rollback().await?;
                return Err(error);
            }
        };
        advance_floor(tx, keys.origin_id, now).await?;
        advance_floor(tx, keys.account_id, now).await?;
        let write = tx.begin().await?;
        let result = keys.decide(&write, input, policy, now).await;
        if result.is_ok() {
            write.commit().await?;
        } else {
            write.rollback().await?;
        }
        result
    }

    async fn prepare(
        &self,
        tx: &DatabaseTransaction,
        input: &ClaimInput<'_>,
        clock: Option<&(dyn Fn() -> i64 + Send + Sync)>,
    ) -> Result<(PreparedClaim, TransactionTime)> {
        let (locked, session_expires) = self.lock(tx).await?;
        let prior = match input.action() {
            Some(action) => locked.action(action).await?,
            None => None,
        };
        // 动作键按账号占位，但只有原双证有权获得原动作的回执或明确冲突。
        let candidate = match &prior {
            Some(applied) => {
                locked
                    .ticket(TicketKey::Id(applied.ticket_id), false)
                    .await?
            }
            None => None,
        };
        let original_credentials = candidate.is_some();
        let result_id = match input {
            ClaimInput::Preview(result) | ClaimInput::Confirm { result, .. } => Some(*result),
            ClaimInput::Receipt(_) => candidate
                .as_ref()
                .filter(|ticket| locked.matches(ticket))
                .map(|ticket| ticket.result_id),
        };
        let round = match result_id {
            Some(result) => {
                lock_round(tx, locked.origin.id, RoundKey::OriginResult(result)).await?
            }
            None => None,
        };
        let ticket = match input {
            ClaimInput::Confirm { ticket, .. } => {
                locked.ticket(TicketKey::Secret(ticket), true).await?
            }
            ClaimInput::Receipt(_) => match candidate.filter(|_| result_id.is_some()) {
                Some(ticket) => locked.ticket(TicketKey::Id(ticket.id), true).await?,
                None => None,
            },
            ClaimInput::Preview(_) => None,
        };
        let applied = match input.action() {
            Some(action) => locked.action(action).await?,
            None => None,
        };
        let now_us = locked_time_us(tx, clock).await?;
        let now = TransactionTime::new(
            ms(now_us.div_euclid(1000))?,
            ms(locked
                .origin
                .clock_floor_ms
                .max(locked.account.clock_floor_ms))?,
        )?;
        if now_us >= session_expires || now.ms() >= ms(locked.guest.expires_at_ms)? {
            return Err(Denial::Unauthenticated.into());
        }
        let credential_until = ms(locked
            .guest
            .expires_at_ms
            .min(session_expires.div_euclid(1000)))?;
        let ticket = ticket.filter(|ticket| {
            locked.matches(ticket)
                && (!matches!(input, ClaimInput::Receipt(_)) || Some(ticket.result_id) == result_id)
        });
        Ok((
            PreparedClaim {
                deployment: self.deployment,
                app: self.app,
                guest: locked.guest,
                session_id: locked.session_id,
                origin_id: locked.origin.id,
                account_id: locked.account.id,
                credential_until,
                round,
                ticket,
                applied,
                original_credentials,
            },
            now,
        ))
    }
}

enum TicketKey<'a> {
    Id(Uuid),
    Secret(&'a Secret),
}

impl LockedClaim<'_> {
    fn matches(&self, ticket: &Ticket) -> bool {
        ticket.guest_credential_id == self.guest.id
            && ticket.origin_id == self.origin.id
            && ticket.account_id == self.account.id
            && ticket.session_id == self.session_id
    }

    async fn action(&self, id: Uuid) -> Result<Option<Applied>> {
        self.tx.query_one_raw(sql!("SELECT ticket_id, applied_at_ms, lookup_until_ms, applied_revision, retained_until_ms
            FROM precision_speed_claim_actions WHERE account_id=$1 AND action_id=$2", self.account.id, id)).await?.map(decode).transpose()
    }

    async fn ticket(&self, key: TicketKey<'_>, lock: bool) -> Result<Option<Ticket>> {
        let mut query = match key {
            TicketKey::Id(id) => sql!(
                "SELECT * FROM precision_speed_claim_tickets WHERE deployment_id=$1 AND app_id=$2 AND account_id=$3 AND id=$4 AND origin_id=$5 AND guest_credential_id=$6 AND session_id=$7",
                self.authority.deployment,
                self.authority.app.as_uuid(),
                self.account.id,
                id,
                self.origin.id,
                self.guest.id,
                self.session_id
            ),
            TicketKey::Secret(secret) => sql!(
                "SELECT * FROM precision_speed_claim_tickets WHERE deployment_id=$1 AND app_id=$2 AND account_id=$3 AND verifier=$4 AND origin_id=$5 AND guest_credential_id=$6 AND session_id=$7",
                self.authority.deployment,
                self.authority.app.as_uuid(),
                self.account.id,
                secret.verifier(TICKET),
                self.origin.id,
                self.guest.id,
                self.session_id
            ),
        };
        if lock {
            query.sql.push_str(" FOR UPDATE");
        }
        self.tx.query_one_raw(query).await?.map(decode).transpose()
    }
}

struct PreparedClaim {
    deployment: Uuid,
    app: AppId,
    guest: GuestRow,
    session_id: i64,
    origin_id: i64,
    account_id: i64,
    credential_until: u64,
    round: Option<RoundRow>,
    ticket: Option<Ticket>,
    applied: Option<Applied>,
    original_credentials: bool,
}

impl PreparedClaim {
    async fn decide(
        &self,
        tx: &DatabaseTransaction,
        input: ClaimInput<'_>,
        policy: Option<&ClaimPolicy>,
        now: TransactionTime,
    ) -> Result<ClaimReply> {
        match input {
            ClaimInput::Preview(id) => self
                .preview(tx, id, policy.ok_or(Denial::Unavailable)?, now)
                .await
                .map(ClaimReply::Preview),
            ClaimInput::Confirm { action, result, .. } => self
                .confirm(tx, action, result, policy, now)
                .await
                .map(ClaimReply::Receipt),
            ClaimInput::Receipt(_) => self.receipt(now).map(ClaimReply::Receipt),
        }
    }

    async fn preview(
        &self,
        tx: &DatabaseTransaction,
        id: Uuid,
        policy: &ClaimPolicy,
        now: TransactionTime,
    ) -> Result<Preview> {
        let scope = Scope {
            deployment: self.deployment,
            app: self.app,
            subject: Subject::Guest(self.guest.guest_subject),
        };
        let row = self.round.as_ref().ok_or(Denial::NotFound)?;
        let record = row
            .scoped_record(self.origin_id, scope, now)?
            .ok_or(Denial::NotFound)?;
        let expires = ms(window(now, policy.ticket_ttl_ms)?)?
            .min(policy.ends_at_ms)
            .min(record.retained_until_ms)
            .min(self.credential_until);
        if now.ms() >= expires {
            return Err(Denial::Unavailable.into());
        }
        let secret = Secret::issue()?;
        tx.execute_raw(sql!("INSERT INTO precision_speed_claim_tickets (deployment_id,app_id,guest_credential_id,origin_id,account_id,
            session_id,result_id,private_revision,verifier,expires_at_ms) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)", self.deployment,
            self.app.as_uuid(), self.guest.id, self.origin_id, self.account_id, self.session_id, id, row.private_revision,
            secret.verifier(TICKET), number(expires)?)).await?;
        Ok(Preview {
            secret,
            expires_at_ms: expires,
            record,
        })
    }

    async fn confirm(
        &self,
        tx: &DatabaseTransaction,
        action: Uuid,
        result: Uuid,
        policy: Option<&ClaimPolicy>,
        now: TransactionTime,
    ) -> Result<Receipt> {
        let ticket = self.ticket.as_ref().ok_or(Denial::Unauthenticated)?;
        if ticket.result_id != result {
            return Err(Denial::NotFound.into());
        }
        if now.ms() >= ms(ticket.expires_at_ms)? {
            return Ok(Receipt::Unresolved);
        }
        if let Some(original) = &self.applied {
            if !self.original_credentials
                || !(original.applied_at_ms..original.lookup_until_ms).contains(&number(now.ms())?)
            {
                return Ok(Receipt::Unresolved);
            }
            if original.ticket_id != ticket.id {
                return Err(Denial::Conflict.into());
            }
            return self.receipt(now);
        }
        let row = self.round.as_ref().ok_or(Denial::NotFound)?;
        if row.summary.is_none() || now.ms() >= ms(row.retained_until_ms)? {
            return Err(Denial::NotFound.into());
        }
        if row.owner_id != self.origin_id || row.private_revision != ticket.private_revision {
            return Err(Denial::ClaimConflict.into());
        }
        let policy = policy.ok_or(Denial::Unavailable)?;
        if now.ms() >= policy.ends_at_ms {
            return Err(Denial::Unavailable.into());
        }
        let lookup_until = window(now, policy.receipt_ttl_ms)?.min(number(self.credential_until)?);
        if lookup_until <= number(now.ms())? {
            return Err(Denial::Unavailable.into());
        }
        let changed: RoundRow = decode(tx.query_one_raw(sql!(round_projection!("UPDATE precision_speed_private_rounds SET owner_id=$2,private_revision=gen_random_uuid()
            WHERE origin_id=$1 AND owner_id=$1 AND result_id=$3 AND private_revision=$4 RETURNING "),
            self.origin_id, self.account_id, result, ticket.private_revision)).await?.ok_or(StoreError::Invariant)?)?;
        tx.execute_raw(sql!("INSERT INTO precision_speed_claim_actions
            (account_id,action_id,ticket_id,applied_at_ms,lookup_until_ms,applied_revision,retained_until_ms) VALUES ($1,$2,$3,$4,$5,$6,$7)",
            self.account_id, action, ticket.id, number(now.ms())?, lookup_until, changed.private_revision, changed.retained_until_ms)).await?;
        let mut effect = changed.effect()?;
        effect.applied_at_ms = now.ms();
        Ok(Receipt::Applied(effect))
    }

    fn receipt(&self, now: TransactionTime) -> Result<Receipt> {
        let (Some(ticket), Some(action)) = (&self.ticket, &self.applied) else {
            return Ok(Receipt::Unresolved);
        };
        if ticket.id != action.ticket_id
            || !(action.applied_at_ms..action.lookup_until_ms).contains(&number(now.ms())?)
        {
            return Ok(Receipt::Unresolved);
        }
        let applied_at_ms = ms(action.applied_at_ms)?;
        let Some(row) = self.round.as_ref().filter(|row| {
            row.owner_id == self.account_id
                && row.private_revision == action.applied_revision
                && row.retained_until_ms == action.retained_until_ms
                && row.summary.is_some()
                && row.comparison_key.is_some()
        }) else {
            return Ok(Receipt::Redacted(applied_at_ms));
        };
        if now.ms() >= ms(action.retained_until_ms)? {
            return Ok(Receipt::Redacted(applied_at_ms));
        }
        let mut effect = row.effect()?;
        effect.applied_at_ms = applied_at_ms;
        Ok(Receipt::Applied(effect))
    }
}

#[cfg(test)]
#[path = "claim_tests.rs"]
mod tests;
