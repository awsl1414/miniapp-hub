use std::collections::BTreeMap;

use sea_orm::entity::prelude::*;
use sea_orm::{DbBackend, QueryOrder, QuerySelect, Statement};

use crate::miniapps::precision_speed::catalog::{
    CatalogError, CatalogSnapshot, SOURCE, SnapshotInfo, SnapshotVersion, SyncSnapshot,
};

use super::_entities::precision_speed_snapshots::{ActiveModel, Column, Entity, Model};

impl ActiveModelBehavior for ActiveModel {}

const RETAINED_SNAPSHOTS: u64 = 10;

impl Model {
    pub(super) async fn get(
        db: &impl ConnectionTrait,
        version: SnapshotVersion,
    ) -> Result<Self, CatalogError> {
        Entity::find_by_id((SOURCE.to_owned(), version.0))
            .one(db)
            .await?
            .ok_or(CatalogError::UnknownVersion)
    }

    fn info(&self) -> SnapshotInfo {
        SnapshotInfo {
            version: SnapshotVersion(self.id),
            source_ref: self.source_ref.clone(),
            content_sha256: self.content_sha256.clone(),
            synced_at: self.synced_at,
        }
    }

    pub(super) fn into_snapshot(self) -> Result<CatalogSnapshot, CatalogError> {
        Ok(CatalogSnapshot {
            info: self.info(),
            nodes: serde_json::from_value::<BTreeMap<_, _>>(self.nodes)
                .map_err(|_| DbErr::Json("节点快照无法解析".to_owned()))?,
        })
    }

    pub(super) async fn store(
        db: &impl ConnectionTrait,
        input: &SyncSnapshot,
        nodes: Json,
    ) -> Result<SnapshotVersion, CatalogError> {
        db.execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "INSERT INTO precision_speed_snapshots (source, content_sha256, source_ref, synced_at, nodes)
             VALUES ($1, $2, $3, $4, $5) ON CONFLICT (source, content_sha256) DO NOTHING",
            [SOURCE.into(), input.content_sha256.as_str().into(), input.source_ref.as_str().into(), input.synced_at.into(), nodes.clone().into()],
        )).await?;
        let row = Entity::find()
            .filter(Column::Source.eq(SOURCE))
            .filter(Column::ContentSha256.eq(&input.content_sha256))
            .one(db)
            .await?
            .filter(|row| row.nodes == nodes)
            .ok_or(CatalogError::DigestMismatch)?;
        Ok(SnapshotVersion(row.id))
    }

    pub(super) async fn prune(
        db: &impl ConnectionTrait,
        keep: SnapshotVersion,
    ) -> Result<(), DbErr> {
        let oldest_retained = Entity::find()
            .filter(Column::Source.eq(SOURCE))
            .order_by_desc(Column::Id)
            .offset(RETAINED_SNAPSHOTS - 1)
            .one(db)
            .await?;
        if let Some(cutoff) = oldest_retained {
            Entity::delete_many()
                .filter(Column::Source.eq(SOURCE))
                .filter(Column::Id.lt(cutoff.id))
                .filter(Column::Id.ne(keep.0))
                .exec(db)
                .await?;
        }
        Ok(())
    }
}
