/// 返回固定清理入口的闭锁原因；当前发布物不具备受管身份和私有交付验证。
#[must_use]
pub const fn fixed_trusted_clean() -> &'static str {
    "trusted-clean 已关闭：未验证受管身份和私有凭据交付。"
}

#[cfg(test)]
mod protocol;

#[cfg(test)]
#[path = "../../../tests/fixtures/miniapp_trusted_jobs_fixed/regression.rs"]
mod regression;
