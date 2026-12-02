use sea_orm::prelude::Uuid;

use super::scope::{CurrentActor, Denial, Scope, TransactionTime};

/// 用户级上报开关；默认开启。关闭只停新轮次写入，已存数据仍可读删。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReportingPreference {
    pub scope: Scope,
    pub enabled: bool,
    /// 最近一次开关动作；用于同键幂等与不同意图冲突，不随时间窗口失效。
    pub last_action: Option<PreferenceAction>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PreferenceAction {
    pub key: Uuid,
    pub enabled: bool,
}

/// 未写入过偏好时按默认开启呈现。
pub(crate) fn default_preference(scope: Scope) -> ReportingPreference {
    ReportingPreference {
        scope,
        enabled: true,
        last_action: None,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PreferenceDecision {
    Propose { enabled: bool },
    ReturnOriginal { enabled: bool },
}

impl ReportingPreference {
    pub(crate) fn decide_change(
        &self,
        actor: &CurrentActor<'_>,
        action_key: Uuid,
        enabled: bool,
        now: TransactionTime,
    ) -> Result<PreferenceDecision, Denial> {
        if !actor.current_at(now) {
            return Err(Denial::Unauthenticated);
        }
        if self.scope != actor.scope() {
            return Err(Denial::NotFound);
        }
        if let Some(last) = self.last_action
            && last.key == action_key
        {
            if last.enabled != enabled {
                return Err(Denial::Conflict);
            }
            return Ok(PreferenceDecision::ReturnOriginal {
                enabled: last.enabled,
            });
        }
        Ok(PreferenceDecision::Propose { enabled })
    }
}

/// 上报开关的当前视图；缺行等价于默认开启。
pub(crate) fn view(preference: &ReportingPreference) -> PreferenceView {
    PreferenceView {
        enabled: preference.enabled,
    }
}

#[derive(serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PreferenceView {
    pub enabled: bool,
}
