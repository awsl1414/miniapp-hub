//! 用已核验的本地双栈 XDB 提供选站提示。

mod xdb;

use std::{
    net::IpAddr,
    path::Path,
    sync::{Arc, RwLock},
    time::Duration,
};

use async_trait::async_trait;
use tokio::{
    sync::Semaphore,
    task,
    time::{Instant, timeout_at},
};

use xdb::XdbPair;
pub use xdb::{COMMUNITY_V3_19_0, LoadError, XdbChecksums};

const SEARCH_SLOTS: usize = 4;
pub const DEFAULT_LOOKUP_BUDGET: Duration = Duration::from_millis(10);

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RegionHint {
    pub province: Option<String>,
    pub city: Option<String>,
    pub operator: Option<Operator>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operator {
    Mobile,
    Telecom,
    Unicom,
    Broadnet,
}

impl Operator {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim() {
            "移动" | "中国移动" | "中国移动通信" | "中国移动通信集团" | "CMCC" => {
                Some(Self::Mobile)
            }
            "电信" | "中国电信" | "中国电信集团" | "CTCC" => Some(Self::Telecom),
            "联通" | "中国联通" | "中国联合网络通信" | "中国联合网络通信集团" | "CUCC" => {
                Some(Self::Unicom)
            }
            "广电" | "中国广电" | "中国广播电视网络" | "CBN" => Some(Self::Broadnet),
            _ => None,
        }
    }
}

pub fn normalize_province(value: &str) -> Option<&str> {
    let value = known_field(value)?;
    let name = match value {
        "内蒙古自治区" => "内蒙古",
        "广西壮族自治区" => "广西",
        "西藏自治区" => "西藏",
        "宁夏回族自治区" => "宁夏",
        "新疆维吾尔自治区" => "新疆",
        _ => value.trim_end_matches(['省', '市']),
    };
    match name {
        "北京" | "天津" | "上海" | "重庆" | "河北" | "山西" | "内蒙古" | "辽宁" | "吉林"
        | "黑龙江" | "江苏" | "浙江" | "安徽" | "福建" | "江西" | "山东" | "河南" | "湖北"
        | "湖南" | "广东" | "广西" | "海南" | "四川" | "贵州" | "云南" | "西藏" | "陕西"
        | "甘肃" | "青海" | "宁夏" | "新疆" => Some(name),
        _ => None,
    }
}

pub fn normalize_city(value: &str) -> Option<&str> {
    let value = known_field(value)?;
    let value = value
        .strip_suffix("地区")
        .or_else(|| value.strip_suffix('市'))
        .unwrap_or(value);
    (!value.is_empty() && value.chars().all(|c| matches!(c, '\u{3400}'..='\u{9fff}')))
        .then_some(value)
}

fn known_field(value: &str) -> Option<&str> {
    let value = value.trim();
    match value {
        "" | "0" | "-" | "未知" | "未分配" | "保留" | "保留地址" | "局域网" | "Reserved"
        | "Unknown" => None,
        _ => Some(value),
    }
}

fn mainland_hint(record: &str) -> Option<RegionHint> {
    let mut fields = record.split('|').map(str::trim);
    let (country, province, city, operator, code) = (
        fields.next()?,
        fields.next()?,
        fields.next()?,
        fields.next()?,
        fields.next()?,
    );
    if fields.next().is_some()
        || country != "中国"
        || code != "CN"
        || [province, city].iter().any(|name| {
            ["香港", "澳门", "台湾"]
                .iter()
                .any(|prefix| name.starts_with(prefix))
        })
    {
        return None;
    }
    let hint = RegionHint {
        province: normalize_province(province).map(str::to_owned),
        city: normalize_city(city).map(str::to_owned),
        operator: Operator::from_name(operator),
    };
    (hint != RegionHint::default()).then_some(hint)
}

#[async_trait]
pub trait RegionLookup: Send + Sync {
    /// 入口负责授权和公网来源校验。查不到或超过预算时，调用方继续使用通用候选。
    async fn lookup(&self, ip: IpAddr) -> Option<RegionHint>;
}

pub struct OfflineRegionLookup {
    active: RwLock<Option<Arc<XdbPair>>>,
    reload_slot: Arc<Semaphore>,
    search_slots: Arc<Semaphore>,
    budget: Duration,
}

impl Default for OfflineRegionLookup {
    fn default() -> Self {
        Self::new(DEFAULT_LOOKUP_BUDGET)
    }
}

impl OfflineRegionLookup {
    pub fn new(budget: Duration) -> Self {
        Self {
            active: RwLock::new(None),
            reload_slot: Arc::new(Semaphore::new(1)),
            search_slots: Arc::new(Semaphore::new(SEARCH_SLOTS)),
            budget,
        }
    }

    /// 仅由启动或后台管理调用。读取两个文件并核验通过后，才发布新的双栈快照。
    pub async fn reload(
        &self,
        directory: impl AsRef<Path> + Send,
        checksums: XdbChecksums,
    ) -> Result<(), LoadError> {
        let directory = directory.as_ref().to_path_buf();
        let permit = Arc::clone(&self.reload_slot)
            .try_acquire_owned()
            .map_err(|_| LoadError::Busy)?;
        let (replacement, permit) = task::spawn_blocking(move || {
            XdbPair::load(&directory, checksums).map(|pair| (Arc::new(pair), permit))
        })
        .await
        .map_err(|_| LoadError::Worker)??;
        let previous = self
            .active
            .write()
            .map_err(|_| LoadError::Worker)?
            .replace(replacement);
        if let Some(previous) = previous {
            // 删除旧文件可能触盘，不在发布锁或异步工作线程上执行。
            task::spawn_blocking(move || {
                let _permit = permit;
                drop(previous);
            });
        }
        Ok(())
    }

    async fn bounded_lookup(
        &self,
        search: impl FnOnce() -> Option<RegionHint> + Send + 'static,
    ) -> Option<RegionHint> {
        let deadline = Instant::now().checked_add(self.budget)?;
        if self.budget.is_zero() {
            return None;
        }
        let permit = Arc::clone(&self.search_slots).try_acquire_owned().ok()?;
        let mut worker = task::spawn_blocking(move || {
            // 超时不能中止已开始的文件读取；占位必须保留到真正退出。
            let _permit = permit;
            (Instant::now() < deadline).then(search).flatten()
        });
        let result = timeout_at(deadline, &mut worker).await;
        if result.is_err() {
            worker.abort();
        }
        if Instant::now() >= deadline {
            return None;
        }
        result.ok()?.ok().flatten()
    }
}

#[async_trait]
impl RegionLookup for OfflineRegionLookup {
    async fn lookup(&self, ip: IpAddr) -> Option<RegionHint> {
        let snapshot = self.active.read().ok()?.clone()?;
        self.bounded_lookup(move || snapshot.search(ip)).await
    }
}

#[cfg(test)]
mod tests;
