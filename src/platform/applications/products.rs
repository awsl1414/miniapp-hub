use std::{collections::HashMap, fmt};

use super::{AppId, Binding, BindingError, validate_binding_iter};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    PrecisionSpeed,
    /// 示例小程序：只提供 CRUD 靶子，不参与任何产品能力。
    MiniprogramDemo,
}

impl Product {
    /// 产品键。配置取值、URL 第一段与 `operationId` 命名空间共用它，只在这里定义一次。
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::PrecisionSpeed => "precision-speed",
            Self::MiniprogramDemo => "miniprogram-demo",
        }
    }

    /// 合法取值全集。配置拒启时的报错与 OpenAPI 的 `x-modules` 都指向它，
    /// 新增产品只改这里。
    pub const ALL: &'static [Self] = &[Self::PrecisionSpeed, Self::MiniprogramDemo];
}

impl TryFrom<&str> for Product {
    type Error = UnknownProduct;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::ALL
            .iter()
            .copied()
            .find(|product| product.key() == value)
            .ok_or(UnknownProduct)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownProduct;

/// 拒启信息必须写出合法取值：部署方看到的就是这一行，不该再去翻文档。
impl fmt::Display for UnknownProduct {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("应用产品声明无效：合法取值为 ")?;
        for (index, product) in Product::ALL.iter().enumerate() {
            if index > 0 {
                f.write_str("、")?;
            }
            f.write_str(product.key())?;
        }
        Ok(())
    }
}

impl std::error::Error for UnknownProduct {}

#[derive(Default)]
pub struct ProductBindings {
    by_app: HashMap<AppId, Product>,
    by_key: HashMap<String, AppId>,
}

impl ProductBindings {
    /// 在组合入口汇总完整应用清单；停用与公共应用也参与身份唯一性校验。
    pub fn register(apps: &[(Binding, bool, Option<Product>)]) -> Result<Self, BindingError> {
        validate_binding_iter(apps.iter().map(|(binding, _, _)| binding))?;
        let mut registered = Self::default();
        for (binding, enabled, product) in apps {
            if let (true, Some(product)) = (enabled, product) {
                registered.by_app.insert(binding.id(), *product);
                registered
                    .by_key
                    .insert(binding.key().to_owned(), binding.id());
            }
        }
        Ok(registered)
    }

    pub(crate) fn has_enabled(&self, product: Product) -> bool {
        self.by_app.values().any(|&binding| binding == product)
    }

    #[must_use]
    pub fn product_for(&self, app: AppId) -> Option<Product> {
        self.by_app.get(&app).copied()
    }

    #[must_use]
    pub fn resolve(&self, key: &str, expected: Product) -> Option<AppId> {
        let app = *self.by_key.get(key)?;
        (self.product_for(app) == Some(expected)).then_some(app)
    }
}

#[cfg(test)]
mod tests {
    use sea_orm::prelude::Uuid;

    use super::*;

    fn binding(id: u128, key: &str, wechat_id: &str) -> Binding {
        Binding::new(
            AppId::new(Uuid::from_u128(id)).unwrap(),
            key.into(),
            wechat_id.into(),
        )
        .unwrap()
    }

    #[test]
    fn only_explicit_enabled_bindings_resolve_exact_keys_to_app_ids() {
        let public = binding(1, "precision-speed", "wx-precision-speed");
        let stopped = binding(2, "stopped", "wx-stopped");
        let a = binding(3, "owner-a", "wx-a");
        let b = binding(4, "owner-b", "wx-b");
        let speed = Product::try_from("precision-speed").unwrap();
        let registry = ProductBindings::register(&[
            (public.clone(), true, None),
            (stopped.clone(), false, Some(speed)),
            (a.clone(), true, Some(speed)),
            (b.clone(), true, Some(speed)),
        ])
        .unwrap();
        for denied in [
            "precision-speed",
            "stopped",
            "unknown",
            "owner-a/",
            "OWNER-A",
            "wx-a",
        ] {
            assert_eq!(registry.resolve(denied, speed), None);
        }
        assert_eq!(registry.resolve(&a.id().as_uuid().to_string(), speed), None);
        for disabled in [
            public.id(),
            stopped.id(),
            AppId::new(Uuid::from_u128(99)).unwrap(),
        ] {
            assert_eq!(registry.product_for(disabled), None);
        }
        assert_eq!(registry.resolve("owner-a", speed), Some(a.id()));
        assert_eq!(registry.resolve("owner-b", speed), Some(b.id()));
        assert_ne!(a.id(), b.id());
        assert_eq!(registry.product_for(a.id()), Some(speed));
        assert_eq!(registry.product_for(b.id()), Some(speed));
    }

    #[test]
    fn product_names_are_exact_and_errors_do_not_echo_input() {
        for product in Product::ALL {
            assert_eq!(Product::try_from(product.key()), Ok(*product));
        }
        for invalid in [
            "",
            "unknown-product",
            "PrecisionSpeed",
            "precision-speed ",
            "community",
            // 改名前后的旧键都不再是合法取值，改名不保留别名。
            "demo-b",
        ] {
            let error = Product::try_from(invalid).unwrap_err();
            assert_eq!(error, UnknownProduct);
            assert_eq!(
                error.to_string(),
                "应用产品声明无效：合法取值为 precision-speed、miniprogram-demo"
            );
            assert_eq!(format!("{error:?}"), "UnknownProduct");
        }
    }

    #[test]
    fn duplicate_app_identity_is_rejected_even_for_unbound_or_disabled_declarations() {
        let first = binding(1, "one", "wx-one");
        for (second, error) in [
            (binding(1, "two", "wx-two"), BindingError::DuplicateId),
            (binding(2, "one", "wx-two"), BindingError::DuplicateKey),
            (
                binding(2, "two", "wx-one"),
                BindingError::DuplicateWechatAppId,
            ),
        ] {
            let result = ProductBindings::register(&[
                (first.clone(), true, Some(Product::PrecisionSpeed)),
                (second, false, None),
            ]);
            assert!(matches!(result, Err(actual) if actual == error));
        }
    }
}
