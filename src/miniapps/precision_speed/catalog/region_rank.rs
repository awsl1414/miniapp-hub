//! 候选的地域、运营商、证据新鲜度与健康档位打分。
//!
//! 读侧按分数从高到低截断候选清单，客户端仍要逐条实测再选最优：这里的顺序只决定
//! 「先给客户端哪些节点探测」，不构成测量结论，也不进排行榜。
//!
//! 项与权重（权重语义，不是可配置项）：
//!
//! | 项 | 权重 | 为什么这样取 |
//! | --- | --- | --- |
//! | 运营商匹配 | 1000 | 同网测速才反映用户真实带宽，跨网测到的是互联瓶颈，两者相差一个量级 |
//! | 同市 | +500 | 市界内通常同城直连，省界内可能跨长途 |
//! | 同省 | +300 | 同省骨干一般比跨省少一跳 |
//! | 距离衰减 | +max(0, 200 - km/10) | 2000 km 归零；越近越可能同城/近城出口，权重压在省市级之下 |
//! | 证据新鲜度 | +50 × (1 - age/window) | 刚测过的证据比接近过期的一半更可信，只在前几名之间打破平手 |
//! | 健康档位 | healthy +200 / degraded +0 | 全段通过比只通 TLS 更可能代表用户可用 |
//!
//! 运营商匹配实现为最高的比较键，而不是加进总分：其余各项合计最多
//! 500 + 300 + 200 + 50 + 200 = 1250，超过 1000，单靠加法会让「同省跨网的满分节点」
//! 压过「同网但异地」的节点。把同网与否提到第一键，等价于给运营商一个高于其余
//! 全部加分之和的权重，也正是「同网优先」这条硬约束想要的结果。
//!
//! 排序稳定：分数相同按候选 ID 字典序，同一 RegionHint 下响应顺序可复现。

use std::cmp::Ordering;

use crate::miniapps::precision_speed::ip_region::{
    Operator, RegionHint, normalize_city, normalize_province,
};

use super::HealthTier;

pub(crate) const SAME_CITY: u32 = 500;
pub(crate) const SAME_PROVINCE: u32 = 300;
pub(crate) const DISTANCE_BASE: f64 = 200.0;
pub(crate) const DISTANCE_KM_PER_POINT: f64 = 10.0;
pub(crate) const FRESHNESS: f64 = 50.0;
pub(crate) const HEALTHY: u32 = 200;

/// 参与排序的节点坐标。两者都缺时不参与距离打分，也不会把缺失当成 0 km。
pub(crate) struct Position {
    pub(crate) lat: f64,
    pub(crate) lon: f64,
}

impl Position {
    /// 只有像坐标的数值才算位置：网页接口可能给空、非法或越界的值，
    /// 这类值只是少一项加分，不能把节点排除出候选。
    pub(crate) fn new(lat: Option<f64>, lon: Option<f64>) -> Option<Self> {
        let (lat, lon) = (lat?, lon?);
        ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon))
            .then_some(Self { lat, lon })
    }
}

/// 一个候选节点在排序时需要的事实。刻意做成本模块的自有视图，而不是直接读
/// `Node`/`Health`：排序只依赖这几项，改动证据结构不会外溢到权重。
pub(crate) struct Ranked<'a> {
    pub(crate) province: Option<&'a str>,
    pub(crate) city: Option<&'a str>,
    pub(crate) operator: Option<&'a str>,
    pub(crate) position: Option<Position>,
    pub(crate) tier: HealthTier,
    pub(crate) age_ms: u64,
    pub(crate) window_ms: u64,
}

/// 排序键。运营商匹配单独放在最前面，保证「同网优先」不被其余加分推翻。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rank {
    operator_match: bool,
    score: f64,
}

impl Rank {
    /// 高者在前；同分按候选 ID 字典序，因此结果只由输入决定。
    pub(crate) fn order(&self, other: &Self, left: &str, right: &str) -> Ordering {
        other
            .operator_match
            .cmp(&self.operator_match)
            .then_with(|| other.score.total_cmp(&self.score))
            .then_with(|| left.cmp(right))
    }
}

/// 打分只看请求带的 RegionHint 与节点事实；没有提示时只剩新鲜度与健康档位。
pub(crate) fn rank(hint: Option<&RegionHint>, node: &Ranked<'_>) -> Rank {
    let operator_match = matches_operator(hint, node.operator);
    let mut score = 0.0;
    let province = same_province(hint, node.province);
    if province {
        score += f64::from(SAME_PROVINCE);
        if same_city(hint, node.city) {
            score += f64::from(SAME_CITY);
        }
    }
    if let (Some(hint), Some(position)) = (hint, &node.position)
        && let Some(center) = hint.province.as_deref().and_then(province_center)
    {
        score += distance_points(center, position);
    }
    score += freshness_points(node.age_ms, node.window_ms);
    if node.tier == HealthTier::Healthy {
        score += f64::from(HEALTHY);
    }
    Rank {
        operator_match,
        score,
    }
}

fn matches_operator(hint: Option<&RegionHint>, node: Option<&str>) -> bool {
    let (Some(want), Some(have)) = (
        hint.and_then(|hint| hint.operator),
        node.and_then(Operator::from_name),
    ) else {
        return false;
    };
    want == have
}

/// 省名两侧都走同一套归一化：XDB 给出的是规范简称，网页接口可能带「省/市」后缀。
fn same_province(hint: Option<&RegionHint>, node: Option<&str>) -> bool {
    let (Some(want), Some(have)) = (
        hint.and_then(|hint| hint.province.as_deref())
            .and_then(normalize_province),
        node.and_then(normalize_province),
    ) else {
        return false;
    };
    want == have
}

fn same_city(hint: Option<&RegionHint>, node: Option<&str>) -> bool {
    let (Some(want), Some(have)) = (
        hint.and_then(|hint| hint.city.as_deref())
            .and_then(normalize_city),
        node.and_then(normalize_city),
    ) else {
        return false;
    };
    want == have
}

/// 距离分：越近越高，2000 km 以上归零。缺失坐标返回 0 而不是满分。
fn distance_points(from: (f64, f64), to: &Position) -> f64 {
    let km = haversine_km(from, (to.lat, to.lon));
    (DISTANCE_BASE - km / DISTANCE_KM_PER_POINT).max(0.0)
}

/// 新鲜度分：窗口内线性衰减，恰好过期返回 0。
fn freshness_points(age_ms: u64, window_ms: u64) -> f64 {
    if window_ms == 0 || age_ms >= window_ms {
        return 0.0;
    }
    let remaining = (window_ms - age_ms) as f64 / window_ms as f64;
    FRESHNESS * remaining
}

/// 球面距离（km）。用 haversine 而不是平面近似：跨省几千公里时平面近似的误差
/// 足以把距离分算错几十分。
pub(crate) fn haversine_km(from: (f64, f64), to: (f64, f64)) -> f64 {
    const EARTH_RADIUS_KM: f64 = 6_371.008_8;
    let (lat1, lon1) = (from.0.to_radians(), from.1.to_radians());
    let (lat2, lon2) = (to.0.to_radians(), to.1.to_radians());
    let half_lat = ((lat2 - lat1) / 2.0).sin();
    let half_lon = ((lon2 - lon1) / 2.0).sin();
    let a = half_lat * half_lat + lat1.cos() * lat2.cos() * half_lon * half_lon;
    2.0 * EARTH_RADIUS_KM * a.sqrt().clamp(-1.0, 1.0).asin()
}

/// 用户位置的近似坐标：XDB 只给到省市，给不出经纬度，因此用省会坐标代表整个省。
///
/// 同市/同省加分承担更细的地理信号；距离项只用来把同一省加分内部的不同城市拉开，
/// 以及在没有同省候选时把邻近省份排在远处省份前面。
fn province_center(province: &str) -> Option<(f64, f64)> {
    let center = match province {
        "北京" => (39.904_2, 116.407_4),
        "天津" => (39.084_2, 117.200_9),
        "河北" => (38.042_8, 114.514_9),
        "山西" => (37.870_6, 112.548_9),
        "内蒙古" => (40.842_4, 111.749_0),
        "辽宁" => (41.805_7, 123.431_5),
        "吉林" => (43.817_1, 125.323_5),
        "黑龙江" => (45.803_8, 126.535_0),
        "上海" => (31.230_4, 121.473_7),
        "江苏" => (32.060_3, 118.796_9),
        "浙江" => (30.274_1, 120.155_1),
        "安徽" => (31.820_6, 117.227_2),
        "福建" => (26.074_5, 119.296_5),
        "江西" => (28.682_0, 115.857_9),
        "山东" => (36.651_2, 117.120_1),
        "河南" => (34.746_6, 113.625_3),
        "湖北" => (30.592_8, 114.305_5),
        "湖南" => (28.228_2, 112.938_8),
        "广东" => (23.129_1, 113.264_4),
        "广西" => (22.817_0, 108.366_5),
        "海南" => (20.044_0, 110.199_9),
        "重庆" => (29.563_0, 106.551_6),
        "四川" => (30.572_8, 104.066_8),
        "贵州" => (26.647_0, 106.630_2),
        "云南" => (25.038_9, 102.718_3),
        "西藏" => (29.652_0, 91.172_1),
        "陕西" => (34.341_6, 108.939_8),
        "甘肃" => (36.061_1, 103.834_3),
        "青海" => (36.617_1, 101.778_2),
        "宁夏" => (38.487_2, 106.230_9),
        "新疆" => (43.825_6, 87.616_8),
        _ => return None,
    };
    Some(center)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranked<'a>(operator: Option<&'a str>, tier: HealthTier) -> Ranked<'a> {
        Ranked {
            province: None,
            city: None,
            operator,
            position: None,
            tier,
            age_ms: 0,
            window_ms: 600_000,
        }
    }

    fn hint(province: &str, city: &str, operator: Operator) -> RegionHint {
        RegionHint {
            province: Some(province.to_owned()),
            city: Some(city.to_owned()),
            operator: Some(operator),
        }
    }

    #[test]
    fn operator_match_outranks_every_other_bonus() {
        let hint = hint("广东", "深圳", Operator::Telecom);
        let mut same_operator = ranked(Some("中国电信"), HealthTier::Degraded);
        same_operator.province = Some("新疆");
        same_operator.city = Some("乌鲁木齐");
        same_operator.position = Some(Position {
            lat: 43.825_6,
            lon: 87.616_8,
        });
        same_operator.age_ms = 599_000;
        let mut cross_operator = ranked(Some("中国联通"), HealthTier::Healthy);
        cross_operator.province = Some("广东");
        cross_operator.city = Some("深圳");
        cross_operator.position = Some(Position {
            lat: 22.543_1,
            lon: 114.057_9,
        });
        let left = rank(Some(&hint), &same_operator);
        let right = rank(Some(&hint), &cross_operator);
        // 跨网节点靠同城、同省、距离与健康档位拿到的加分确实高于同网节点，
        // 单靠总分排序会把它排前面；同网与否因此是独立的第一比较键。
        assert!(right.score > left.score, "跨网节点靠其余加分反超总分");
        assert_eq!(left.order(&right, "same", "cross"), Ordering::Less);
        assert_eq!(right.order(&left, "cross", "same"), Ordering::Greater);
    }

    #[test]
    fn same_city_beats_same_province_beats_nothing() {
        let hint = hint("广东", "深圳", Operator::Telecom);
        let mut city = ranked(None, HealthTier::Healthy);
        city.province = Some("广东");
        city.city = Some("深圳市");
        let mut province = ranked(None, HealthTier::Healthy);
        province.province = Some("广东");
        province.city = Some("广州");
        let mut other = ranked(None, HealthTier::Healthy);
        other.province = Some("湖南");
        let scores = [
            rank(Some(&hint), &city).score,
            rank(Some(&hint), &province).score,
            rank(Some(&hint), &other).score,
        ];
        assert!(scores[0] > scores[1] && scores[1] > scores[2], "{scores:?}");
    }

    #[test]
    fn distance_decays_to_zero_and_missing_coordinates_score_nothing() {
        let center = province_center("广东").unwrap();
        let near = Position {
            lat: 23.129_1,
            lon: 113.264_4,
        };
        let far = Position {
            lat: 43.825_6,
            lon: 87.616_8,
        };
        assert!(distance_points(center, &near) > 190.0);
        assert_eq!(distance_points(center, &far), 0.0);
        let mut hint = hint("广东", "深圳", Operator::Telecom);
        let mut node = ranked(None, HealthTier::Healthy);
        node.province = Some("广西");
        // 新鲜度在这条用例里归零，便于只观察地域项。
        node.age_ms = node.window_ms;
        assert_eq!(
            rank(Some(&hint), &node).score,
            f64::from(HEALTHY),
            "缺坐标不应被当成 0 km 拿满分"
        );
        hint.operator = None;
        assert_eq!(rank(Some(&hint), &node).score, f64::from(HEALTHY));
    }

    #[test]
    fn haversine_matches_known_city_pairs() {
        let beijing = (39.904_2, 116.407_4);
        let guangzhou = (23.129_1, 113.264_4);
        let km = haversine_km(beijing, guangzhou);
        assert!((1_880.0..1_920.0).contains(&km), "{km}");
        assert_eq!(haversine_km(beijing, beijing), 0.0);
    }

    #[test]
    fn freshness_decays_and_expires_to_zero() {
        assert_eq!(freshness_points(0, 100), FRESHNESS);
        assert_eq!(freshness_points(50, 100), FRESHNESS / 2.0);
        assert_eq!(freshness_points(100, 100), 0.0);
        assert_eq!(freshness_points(200, 100), 0.0);
        assert_eq!(freshness_points(0, 0), 0.0);
    }

    #[test]
    fn healthy_outranks_degraded_on_equal_geography() {
        let hint = hint("广东", "深圳", Operator::Telecom);
        let mut node = ranked(Some("中国电信"), HealthTier::Degraded);
        node.province = Some("广东");
        node.city = Some("深圳");
        let degraded = rank(Some(&hint), &node).score;
        node.tier = HealthTier::Healthy;
        assert!(rank(Some(&hint), &node).score > degraded);
    }

    #[test]
    fn every_normalized_province_has_a_center() {
        for province in [
            "北京",
            "天津",
            "河北",
            "山西",
            "内蒙古",
            "辽宁",
            "吉林",
            "黑龙江",
            "上海",
            "江苏",
            "浙江",
            "安徽",
            "福建",
            "江西",
            "山东",
            "河南",
            "湖北",
            "湖南",
            "广东",
            "广西",
            "海南",
            "重庆",
            "四川",
            "贵州",
            "云南",
            "西藏",
            "陕西",
            "甘肃",
            "青海",
            "宁夏",
            "新疆",
        ] {
            let (lat, lon) = province_center(province).expect(province);
            assert!((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon));
        }
        assert!(province_center("香港").is_none());
    }
}
