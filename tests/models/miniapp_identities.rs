use miniapp_hub::models::{
    _entities::miniapp_identities::{ActiveModel, Entity},
    miniapp_sessions::Model as Session,
};
use sea_orm::{ActiveValue::Set, SqlErr, entity::prelude::*};

use super::two_apps;

#[tokio::test]
async fn postgres_enforces_app_scoped_open_id_uniqueness_without_normalization() {
    crate::common::db::Scope::run(async |scope| {
        let db = scope.db().clone();
        let (a, b) = two_apps(&db).await;
        let a_user = Session::issue(&db, a, "same-open-id", [1; 32])
            .await
            .unwrap()
            .user_id;
        let b_user = Session::issue(&db, b, "same-open-id", [2; 32])
            .await
            .unwrap()
            .user_id;
        let case_variant = Session::issue(&db, a, "Same-open-id", [3; 32])
            .await
            .unwrap()
            .user_id;
        assert_ne!(a_user, b_user);
        assert_ne!(a_user, case_variant);
        assert_ne!(b_user, case_variant);
        let error = ActiveModel {
            app_id: Set(a.as_uuid()),
            open_id: Set("same-open-id".into()),
            ..Default::default()
        }
        .insert(&db)
        .await
        .unwrap_err();
        assert!(matches!(
            error.sql_err(),
            Some(SqlErr::UniqueConstraintViolation(_))
        ));
        assert_eq!(Entity::find().count(&db).await.unwrap(), 3);
        Ok(())
    })
    .await
    .unwrap();
}
