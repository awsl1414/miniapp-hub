//! 精准测速节点握手的 TLS 信任根：使用操作系统信任库。
//!
//! speedtest.cn 节点证书由 GDCA 等中国商业 CA 签发，不在 Mozilla 根集内。
//! 系统信任库（curl、reqwest 的平台校验器同样读取它）包含这些 CA，因此节点
//! 握手必须使用系统根，而不是编译期固定根集。信任根来源改变不影响校验强度：
//! rustls 仍执行完整证书链、有效期与主机名校验；本模块不提供关闭校验的入口。
//!
//! 信任系统 CA 存储意味着节点是否可信跟随部署主机的 CA 包。加载不到任何根
//! 证书时直接报错，不回退到内置根或跳过校验，避免静默放过本应信任的节点。

use rustls::{RootCertStore, pki_types::CertificateDer};

use crate::telemetry::LogDomain;

/// 读取系统信任库并返回可用于 rustls 的根证书集。
pub(crate) fn system_roots() -> Result<RootCertStore, SystemRootsError> {
    let loaded = rustls_native_certs::load_native_certs();
    let errors = loaded.errors.len();
    for error in &loaded.errors {
        crate::log_warn!(
            LogDomain::MINIAPP_PRECISION_SPEED,
            error = %error,
            "precision_speed_tls_root_load_error"
        );
    }
    roots_from_loaded(loaded.certs, errors)
}

/// 平台返回的证书里可能混有 rustls 不接受的条目；只要仍有可用根就继续，
/// 但一个都没有时必须失败，否则握手会变成无条件拒绝而难以诊断。
pub(crate) fn roots_from_loaded(
    certs: Vec<CertificateDer<'static>>,
    errors: usize,
) -> Result<RootCertStore, SystemRootsError> {
    let (roots, ignored) = root_store_from_certificates(certs);
    if ignored > 0 {
        crate::log_warn!(
            LogDomain::MINIAPP_PRECISION_SPEED,
            ignored,
            "precision_speed_tls_root_unparsable"
        );
    }
    if roots.is_empty() {
        crate::log_error!(
            LogDomain::MINIAPP_PRECISION_SPEED,
            errors,
            "precision_speed_tls_system_roots_empty"
        );
        return Err(SystemRootsError::Unavailable { errors });
    }
    crate::log_info!(
        LogDomain::MINIAPP_PRECISION_SPEED,
        roots = roots.len(),
        errors,
        "precision_speed_tls_system_roots_loaded"
    );
    Ok(roots)
}

/// 与系统根加载共用同一条证书入库路径；测试用它注入平台证书集合。
pub(crate) fn root_store_from_certificates(
    certs: impl IntoIterator<Item = CertificateDer<'static>>,
) -> (RootCertStore, usize) {
    let mut roots = RootCertStore::empty();
    let (_, ignored) = roots.add_parsable_certificates(certs);
    (roots, ignored)
}

/// 按系统 CA 包的文件格式解析一段 PEM，供测试模拟平台信任库内容。
#[cfg(test)]
pub(crate) fn root_store_from_pem(pem: &[u8]) -> Result<RootCertStore, SystemRootsError> {
    use rustls::pki_types::pem::PemObject as _;

    let mut certs = Vec::new();
    let mut errors = 0;
    for item in CertificateDer::pem_slice_iter(pem) {
        match item {
            Ok(cert) => certs.push(cert),
            // 单个条目解析失败只计数：`Unavailable { errors }` 已经把数量报给断言，
            // 解析器原文取决于 rustls 内部错误，存下来既不稳定也不帮助定位。
            Err(_) => errors += 1,
        }
    }
    roots_from_loaded(certs, errors)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub(crate) enum SystemRootsError {
    #[error("系统信任库没有可用根证书（读取错误 {errors} 个）")]
    Unavailable { errors: usize },
}

#[cfg(test)]
mod tests {
    use super::*;

    const CA_DER: &[u8] =
        include_bytes!("../../../../tests/fixtures/precision_speed/health/ca.der");
    const CA_PEM: &[u8] =
        include_bytes!("../../../../tests/fixtures/precision_speed/health/ca.pem");

    #[test]
    fn empty_platform_store_is_an_error() {
        assert!(matches!(
            roots_from_loaded(Vec::new(), 2),
            Err(SystemRootsError::Unavailable { errors: 2 })
        ));
    }

    #[test]
    fn platform_ca_outside_mozilla_roots_is_accepted() {
        // 夹具 CA 由测试自建，必然不在 Mozilla 根集内；这条路径正是
        // GDCA 签发节点在真实信任库中的情形。
        let (roots, ignored) = root_store_from_certificates([CertificateDer::from(CA_DER)]);
        assert_eq!(ignored, 0);
        assert_eq!(roots.len(), 1);

        let loaded = root_store_from_pem(CA_PEM).unwrap();
        assert_eq!(loaded.len(), 1);
    }
}
