use miniapp_hub::{
    models::_entities::miniapp_applications::{ActiveModel, Entity},
    platform::applications::{
        AppId, Binding, BindingError, ensure_bindings, is_valid_key, validate_bindings,
    },
};
use sea_orm::{ActiveValue::Set, QueryOrder, SqlErr, entity::prelude::*};

use super::{binding, truncate};

#[test]
fn validates_binding_fields_and_all_three_unique_keys_without_a_database() {
    for invalid in ["", "a--b", "-ab", "ab-", "Hi", "a_b", "é", "a\n"] {
        assert!(!is_valid_key(invalid));
    }
    assert!(!is_valid_key(&"a".repeat(64)));
    assert!(is_valid_key(&"0".repeat(63)));
    assert!(is_valid_key("a1-b2"));
    assert_eq!(AppId::new(Uuid::nil()), Err(BindingError::NilId));
    let a = binding(1, "app-a", "wxA");
    assert_eq!(
        Binding::new(a.id(), "A".into(), "wxA".into()),
        Err(BindingError::InvalidKey)
    );
    for invalid in ["", " ", "wx\0A"] {
        assert_eq!(
            Binding::new(a.id(), "a".into(), invalid.into()),
            Err(BindingError::InvalidWechatAppId)
        );
    }
    for (other, expected) in [
        (binding(1, "app-b", "wxB"), BindingError::DuplicateId),
        (binding(2, "app-a", "wxB"), BindingError::DuplicateKey),
        (
            binding(2, "app-b", "wxA"),
            BindingError::DuplicateWechatAppId,
        ),
        (a.clone(), BindingError::DuplicateId),
    ] {
        assert_eq!(validate_bindings(&[a.clone(), other]), Err(expected));
    }
}

#[tokio::test]
async fn explicit_ids_survive_repeat_registration_and_empty_rebuild_in_reverse_order() {
    crate::common::db::Scope::run(async |scope| {
        let db = scope.db().clone();
        let a = binding(2, "app-a", "wxA");
        let b = binding(1, "app-b", "wxB");
        let forward = [a.clone(), b.clone()];
        let reverse = [b, a];
        let (first, second) = tokio::join!(
            ensure_bindings(&db, &forward),
            ensure_bindings(&db, &reverse)
        );
        first.unwrap();
        second.unwrap();
        let before = Entity::find()
            .order_by_asc(miniapp_hub::models::_entities::miniapp_applications::Column::Key)
            .all(&db)
            .await
            .unwrap();
        assert_eq!(before.len(), 2);
        assert_eq!(before[0].id, forward[0].id().as_uuid());
        assert_eq!(before[1].id, forward[1].id().as_uuid());
        truncate(scope).await;
        ensure_bindings(&db, &reverse).await.unwrap();
        let after = Entity::find()
            .order_by_asc(miniapp_hub::models::_entities::miniapp_applications::Column::Key)
            .all(&db)
            .await
            .unwrap();
        assert_eq!(before, after);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn conflicts_on_any_index_never_rebind_and_roll_back_the_entire_batch() {
    crate::common::db::Scope::run(async |scope| {
        let db = scope.db().clone();
        let original = binding(1, "app-a", "wxA");
        ensure_bindings(&db, &[original]).await.unwrap();
        let before = Entity::find().all(&db).await.unwrap();

        for conflict in [
            binding(1, "other", "wxOther"),
            binding(2, "app-a", "wxOther"),
            binding(2, "other", "wxA"),
        ] {
            let earlier = binding(3, "new-app", "wxNew");
            assert!(
                ensure_bindings(&db, &[earlier, conflict.clone()])
                    .await
                    .is_err()
            );
            assert_eq!(Entity::find().all(&db).await.unwrap(), before);
            let error = ActiveModel {
                id: Set(conflict.id().as_uuid()),
                key: Set(conflict.key().to_owned()),
                wechat_app_id: Set(conflict.wechat_app_id().to_owned()),
            }
            .insert(&db)
            .await
            .unwrap_err();
            assert!(matches!(
                error.sql_err(),
                Some(SqlErr::UniqueConstraintViolation(_))
            ));
        }
        Ok(())
    })
    .await
    .unwrap();
}
