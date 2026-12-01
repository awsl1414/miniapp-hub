use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr, IsolationLevel,
    Statement, TransactionTrait, prelude::Uuid,
};
use serde::{Deserialize, Serialize};

use crate::platform::{
    applications::AppId,
    auth::{AuthError, Authenticated},
};

pub(crate) const NICKNAME: &str = "nickname";
pub(crate) const PHONE: &str = "phone";
pub(crate) const AVATAR: &str = "avatar";

#[derive(Clone, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Purpose {
    pub id: String,
    pub description: String,
    pub data_types: Vec<String>,
}

#[derive(Serialize, utoipa::ToSchema)]
pub(crate) struct PrivacyNotice {
    pub version: String,
    pub purposes: Vec<Purpose>,
}

#[derive(Debug)]
pub(crate) enum PrivacyError {
    NotFound,
    Unauthorized,
    InvalidInput,
    Conflict,
    Rejected,
    Unavailable,
    Storage,
}

impl From<DbErr> for PrivacyError {
    fn from(_: DbErr) -> Self {
        Self::Storage
    }
}

impl From<AuthError> for PrivacyError {
    fn from(error: AuthError) -> Self {
        match error {
            AuthError::Unauthorized => Self::Unauthorized,
            _ => Self::Storage,
        }
    }
}

pub(crate) type Result<T> = std::result::Result<T, PrivacyError>;

pub(super) fn sql(query: &str, values: impl IntoIterator<Item = sea_orm::Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, query, values)
}

impl PrivacyNotice {
    pub async fn current(db: &impl ConnectionTrait, app: AppId) -> Result<Option<Self>> {
        db.query_one_raw(sql(
            "SELECT version, purposes FROM miniapp_privacy_notices
             WHERE app_id = $1 ORDER BY publication DESC LIMIT 1",
            [app.as_uuid().into()],
        ))
        .await?
        .map(|row| {
            let purposes = serde_json::from_value(row.try_get("", "purposes")?)
                .map_err(|_| PrivacyError::Storage)?;
            Ok(Self {
                version: row.try_get("", "version")?,
                purposes,
            })
        })
        .transpose()
    }

    pub async fn publish(
        db: &DatabaseTransaction,
        app: AppId,
        version: &str,
        purposes: &[Purpose],
    ) -> Result<()> {
        let purposes = serde_json::to_value(purposes).map_err(|_| PrivacyError::Storage)?;
        db.query_one_raw(sql(
            "SELECT id FROM miniapp_applications WHERE id = $1 FOR NO KEY UPDATE",
            [app.as_uuid().into()],
        ))
        .await?;
        let inserted = db.execute_raw(sql(
            "INSERT INTO miniapp_privacy_notices (app_id, version, purposes) VALUES ($1, $2, $3)
             ON CONFLICT (app_id, version) DO NOTHING",
            [app.as_uuid().into(), version.into(), purposes.clone().into()],
        )).await?.rows_affected();
        if inserted == 0 {
            let Some(current) = Self::current(db, app).await? else {
                return Err(PrivacyError::Storage);
            };
            if current.version != version
                || serde_json::to_value(current.purposes).ok().as_ref() != Some(&purposes)
            {
                return Err(PrivacyError::Conflict);
            }
        }
        Ok(())
    }

    pub fn allows(&self, purpose: &str) -> bool {
        self.purposes.iter().any(|item| item.id == purpose)
    }
}

pub(crate) struct Subject {
    pub db: DatabaseTransaction,
    app: Uuid,
    user: Uuid,
}

impl Subject {
    pub async fn for_read(db: &DatabaseConnection, actor: &Authenticated) -> Result<Self> {
        let subject = Self::lock_subject(db, actor, false).await?;
        actor.revalidate(&subject.db).await?;
        Ok(subject)
    }

    pub async fn for_write(db: &DatabaseConnection, actor: &Authenticated) -> Result<WriteSubject> {
        Self::write_with_budget(db, actor, false).await
    }

    pub async fn for_phone_write(
        db: &DatabaseConnection,
        actor: &Authenticated,
    ) -> Result<WriteSubject> {
        Self::write_with_budget(db, actor, true).await
    }

    async fn write_with_budget(
        db: &DatabaseConnection,
        actor: &Authenticated,
        phone: bool,
    ) -> Result<WriteSubject> {
        let subject = Self::lock_subject(db, actor, phone).await?;
        actor
            .lock_for_write(&subject.db, actor.app_id(), subject.user)
            .await?;
        Ok(WriteSubject(subject))
    }

    async fn lock_subject(
        db: &DatabaseConnection,
        actor: &Authenticated,
        phone: bool,
    ) -> Result<Self> {
        Self::lock_ids(db, actor.app_id(), actor.user_id(), phone).await
    }

    pub(super) async fn lock_ids(
        db: &DatabaseConnection,
        app: AppId,
        user: Uuid,
        bounded: bool,
    ) -> Result<Self> {
        let db = db
            .begin_with_config(Some(IsolationLevel::ReadCommitted), None)
            .await?;
        if bounded {
            // 请求取消时，数据库仍须有自己的锁等待与语句上限。
            db.execute_unprepared(
                "SET LOCAL lock_timeout = '750ms'; SET LOCAL statement_timeout = '1500ms'",
            )
            .await?;
        }
        if !Self::lock_scope_in(&db, app, user).await? {
            return Err(PrivacyError::Unauthorized);
        }
        Ok(Self {
            db,
            app: app.as_uuid(),
            user,
        })
    }

    pub(crate) async fn lock_scope_in(
        db: &DatabaseTransaction,
        app: AppId,
        user: Uuid,
    ) -> std::result::Result<bool, sea_orm::DbErr> {
        // 发布声明与主体事务统一先锁应用；主体锁无需持久化空资料，也不挡身份外键的键共享锁。
        let app = app.as_uuid();
        db.query_one_raw(sql(
            "SELECT id FROM miniapp_applications WHERE id = $1 FOR SHARE",
            [app.into()],
        ))
        .await?;
        Ok(db
            .query_one_raw(sql(
                "SELECT id FROM miniapp_identities WHERE app_id = $1 AND id = $2 FOR NO KEY UPDATE",
                [app.into(), user.into()],
            ))
            .await?
            .is_some())
    }

    pub fn binding_ids(&self) -> (Uuid, Uuid) {
        (self.app, self.user)
    }

    pub fn statement(
        &self,
        query: &str,
        extra: impl IntoIterator<Item = sea_orm::Value>,
    ) -> Statement {
        sql(
            query,
            [self.app.into(), self.user.into()].into_iter().chain(extra),
        )
    }

    pub async fn commit(self) -> Result<()> {
        self.db.commit().await?;
        Ok(())
    }

    pub async fn grant_event(&self, version: &str, purpose: &str) -> Result<Option<i64>> {
        self.db
            .query_one_raw(self.statement(
                "SELECT event_id FROM miniapp_privacy_consents WHERE app_id = $1 AND user_id = $2
             AND notice_version = $3 AND purpose = $4 AND granted",
                [version.into(), purpose.into()],
            ))
            .await?
            .map(|row| row.try_get("", "event_id").map_err(Into::into))
            .transpose()
    }

    pub async fn erase_fence(&self) -> Result<Option<Uuid>> {
        self.db
            .query_one_raw(self.statement(
                "SELECT generation FROM miniapp_privacy_erase_fences
             WHERE app_id = $1 AND user_id = $2 AND expires_at > statement_timestamp()",
                [],
            ))
            .await?
            .map(|row| row.try_get("", "generation").map_err(Into::into))
            .transpose()
    }
}

pub(crate) struct WriteSubject(Subject);

impl std::ops::Deref for WriteSubject {
    type Target = Subject;

    fn deref(&self) -> &Subject {
        &self.0
    }
}

impl WriteSubject {
    pub async fn commit(self) -> Result<()> {
        self.0.commit().await
    }

    pub async fn set_consent(&self, version: &str, purpose: &str, granted: bool) -> Result<()> {
        if granted {
            self.db.execute_raw(self.statement(
                "INSERT INTO miniapp_privacy_consents (app_id, user_id, notice_version, purpose, granted)
                 VALUES ($1, $2, $3, $4, TRUE)
                 ON CONFLICT (app_id, user_id, purpose) DO UPDATE SET
                    notice_version = EXCLUDED.notice_version, granted = TRUE,
                    acted_at = EXCLUDED.acted_at, event_id = DEFAULT
                 WHERE NOT miniapp_privacy_consents.granted OR miniapp_privacy_consents.notice_version <> EXCLUDED.notice_version",
                [version.into(), purpose.into()],
            )).await?;
        } else {
            self.db.execute_raw(self.statement(
                "UPDATE miniapp_privacy_consents SET granted = FALSE, acted_at = statement_timestamp()
                 WHERE app_id = $1 AND user_id = $2 AND purpose = $3 AND granted",
                [purpose.into()],
            )).await?;
        }
        Ok(())
    }

    pub async fn erase(&self) -> Result<()> {
        let profile = self
            .db
            .execute_raw(self.statement(
                "DELETE FROM miniapp_profiles WHERE app_id = $1 AND user_id = $2",
                [],
            ))
            .await?;
        let consents = self
            .db
            .execute_raw(self.statement(
                "DELETE FROM miniapp_privacy_consents WHERE app_id = $1 AND user_id = $2",
                [],
            ))
            .await?;
        if profile.rows_affected() + consents.rows_affected() > 0 {
            self.db
                .execute_raw(self.statement(
                    "INSERT INTO miniapp_privacy_erase_fences (app_id, user_id, expires_at)
                 VALUES ($1, $2, statement_timestamp() + INTERVAL '30 seconds')
                 ON CONFLICT (app_id, user_id) DO UPDATE SET
                    generation = EXCLUDED.generation, expires_at = EXCLUDED.expires_at",
                    [],
                ))
                .await?;
        }
        Ok(())
    }
}

pub(crate) async fn purge_expired_fences(db: &DatabaseConnection) -> Result<u64> {
    Ok(db
        .execute_raw(sql(
            "WITH expired AS (
            SELECT app_id, user_id FROM miniapp_privacy_erase_fences
            WHERE expires_at <= statement_timestamp()
            ORDER BY expires_at, app_id, user_id LIMIT 1000 FOR UPDATE SKIP LOCKED
         ) DELETE FROM miniapp_privacy_erase_fences AS fence USING expired
           WHERE fence.app_id = expired.app_id AND fence.user_id = expired.user_id",
            [],
        ))
        .await?
        .rows_affected())
}
