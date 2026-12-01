use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use loco_rs::{Error, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::{
    candidates::CandidateSettings, community::Community, ingress::Ingress,
    public_egress::PublicEgressSettings,
};
use crate::{
    integrations::wechat::SecretReader,
    platform::{
        applications::Product,
        auth::Clock,
        content_safety::text::TextSafety,
        settings::{SecretRef, ValidatedPlatform},
    },
};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    #[serde(deserialize_with = "crate::platform::settings::present_secret_ref")]
    community_cursor_key_env: Option<SecretRef>,
    /// 成绩部署标识；同一部署共享不透明游标和公开版本签名域。缺失时成绩路由不装配。
    #[serde(deserialize_with = "crate::platform::settings::present_secret_ref")]
    results_deployment_env: Option<SecretRef>,
    candidates: crate::platform::settings::Object<CandidateSettings>,
    public_egress: crate::platform::settings::Object<PublicEgressSettings>,
    /// 采集作业参数由采集进程自己解析；这里登记该键，产品命名空间才能继续严格校验。
    #[allow(dead_code, reason = "采集作业在独立调度进程里读取该字段")]
    catalog: crate::platform::settings::Object<super::catalog::web_job::Settings>,
    /// 健康测量作业参数同理只在调度进程读取；启动只做结构校验。
    #[allow(dead_code, reason = "健康测量作业在独立调度进程里读取该字段")]
    health: crate::platform::settings::Object<super::catalog::health::Settings>,
}

pub(crate) struct Startup {
    pub(crate) community: CommunityStartup,
    pub(crate) candidates: CandidateSettings,
    pub(crate) ingress: Arc<Ingress>,
    pub(crate) public_egress: PublicEgressSettings,
    pub(crate) results: ResultsStartup,
}

/// 成绩路由的部署游标键；缺失时保持闭锁，不生成合成部署。
pub(crate) struct ResultsStartup(Option<SecretRef>);

pub(crate) struct CommunityStartup(Option<SecretRef>);

impl Settings {
    pub(crate) fn validate(self, platform: &ValidatedPlatform) -> Result<Startup> {
        let ingress = Arc::new(self.candidates.0.validate()?);
        if self
            .community_cursor_key_env
            .as_ref()
            .is_some_and(|reference| !platform.is_independent_app_secret(reference))
        {
            return Err(Error::string(
                "Precision Speed 社区需要独立的大写游标签名秘密引用",
            ));
        }
        let community = if platform.products.has_enabled(Product::PrecisionSpeed) {
            Some(
                self.community_cursor_key_env
                    .ok_or_else(|| Error::string("Precision Speed 社区需要独立游标签名秘密引用"))?,
            )
        } else {
            None
        };
        if self
            .results_deployment_env
            .as_ref()
            .is_some_and(|reference| !platform.is_independent_app_secret(reference))
        {
            return Err(Error::string(
                "Precision Speed 成绩需要独立的大写部署与游标秘密引用",
            ));
        }
        Ok(Startup {
            community: CommunityStartup(community),
            candidates: self.candidates.0,
            ingress,
            public_egress: self.public_egress.0,
            results: ResultsStartup(self.results_deployment_env),
        })
    }
}

impl CommunityStartup {
    pub(crate) fn prepare(
        self,
        secrets: &dyn SecretReader,
        clock: Option<Clock>,
        review: Option<Arc<dyn TextSafety>>,
    ) -> Result<Option<Arc<Community>>> {
        let Some(reference) = self.0 else {
            return Ok(None);
        };
        let invalid = || Error::string("Precision Speed 社区游标签名秘密不可用或不足 32 字节");
        let value = reference.read_value(secrets).ok_or_else(invalid)?;
        let key = STANDARD.decode(value).map_err(|_| invalid())?;
        if key.len() < 32 {
            return Err(invalid());
        }
        let clock = clock.unwrap_or_else(|| {
            Arc::new(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64
            })
        });
        Ok(Some(Arc::new(Community::new(
            clock,
            Sha256::digest(key).into(),
            review,
            Duration::from_millis(700),
        ))))
    }
}

impl ResultsStartup {
    /// 读取部署标识与游标键；任何缺失都返回 `None`，成绩路由因此保持不可用。
    pub(crate) fn prepare(
        self,
        secrets: &dyn SecretReader,
    ) -> Result<Option<super::results::production::DeploymentKeys>> {
        let Some(reference) = self.0 else {
            return Ok(None);
        };
        let invalid = || Error::string("Precision Speed 成绩部署秘密不可用或不足 32 字节");
        let value = reference.read_value(secrets).ok_or_else(invalid)?;
        // 秘密内容是「部署 UUID:游标键 base64」两段，部署 UUID 与签名键各自独立。
        let (deployment, cursor) = value.split_once(':').ok_or_else(invalid)?;
        let deployment = deployment.parse().map_err(|_| invalid())?;
        let key = STANDARD.decode(cursor).map_err(|_| invalid())?;
        if key.len() < 32 {
            return Err(invalid());
        }
        Ok(Some(super::results::production::DeploymentKeys::new(
            deployment,
            Sha256::digest(key).into(),
        )))
    }
}
