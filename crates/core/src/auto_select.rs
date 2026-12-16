use crate::batch::{run_batch_latency, BatchNodeResult, BatchNodeStatus};
use crate::nodes::Node;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UserGeoInfo {
    pub ip: String,
    pub province: String,
    pub city: String,
    pub isp: String,
    pub raw_isp: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoSelectResult {
    pub geo: UserGeoInfo,
    pub best_node: Option<Node>,
    pub best_latency_ms: Option<f64>,
    pub candidates: Vec<Node>,
    pub probes: Vec<BatchNodeResult>,
}

pub fn normalize_province(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed
        .to_ascii_lowercase()
        .trim_end_matches(" province")
        .trim()
        .to_string();
    let mapped = match lower.as_str() {
        "beijing" => Some("北京"),
        "tianjin" => Some("天津"),
        "shanghai" => Some("上海"),
        "chongqing" => Some("重庆"),
        "hebei" => Some("河北"),
        "shanxi" => Some("山西"),
        "liaoning" => Some("辽宁"),
        "jilin" => Some("吉林"),
        "heilongjiang" => Some("黑龙江"),
        "jiangsu" => Some("江苏"),
        "zhejiang" => Some("浙江"),
        "anhui" => Some("安徽"),
        "fujian" => Some("福建"),
        "jiangxi" => Some("江西"),
        "shandong" => Some("山东"),
        "henan" => Some("河南"),
        "hubei" => Some("湖北"),
        "hunan" => Some("湖南"),
        "guangdong" => Some("广东"),
        "hainan" => Some("海南"),
        "sichuan" => Some("四川"),
        "guizhou" => Some("贵州"),
        "yunnan" => Some("云南"),
        "shaanxi" => Some("陕西"),
        "gansu" => Some("甘肃"),
        "qinghai" => Some("青海"),
        "neimenggu" | "inner mongolia" => Some("内蒙古"),
        "guangxi" => Some("广西"),
        "xizang" | "tibet" => Some("西藏"),
        "ningxia" => Some("宁夏"),
        "xinjiang" => Some("新疆"),
        _ => None,
    };
    if let Some(zh) = mapped {
        return zh.to_string();
    }
    let mut s = trimmed.to_string();
    for suffix in [
        "维吾尔自治区",
        "壮族自治区",
        "回族自治区",
        "自治区",
        "特别行政区",
        "省",
        "市",
    ] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.trim().to_string();
            break;
        }
    }
    s
}

pub fn normalize_city(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for suffix in ["市", "地区", "自治州"] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.trim().to_string();
            break;
        }
    }
    s
}

pub fn normalize_isp_with_asn(raw: &str, asn: Option<u32>) -> String {
    let by_name = normalize_isp(raw);
    if !by_name.is_empty() {
        return by_name;
    }
    if let Some(num) = asn {
        return match num {
            4134 | 4809 | 4811 | 4812 | 4813 | 4816 | 4835 | 17638 | 134774 => "电信".into(),
            4837 | 9929 | 4808 | 17621 | 17622 | 17623 | 17633 | 17816 => "联通".into(),
            9808 | 9394 | 24400 | 24547 | 56040..=56048 => "移动".into(),
            7641 | 139743 => "广电网".into(),
            4538 | 24355 => "教育网".into(),
            _ => String::new(),
        };
    }
    String::new()
}

pub fn normalize_isp(raw: &str) -> String {
    let low = raw.to_ascii_lowercase();
    if low.contains("电信")
        || low.contains("telecom")
        || low.contains("chinanet")
        || low.contains("ctcc")
        || low.contains("chinatelecom")
        || low.contains("as4134")
        || low.contains("as4809")
        || low.contains("as4812")
    {
        return "电信".into();
    }
    if low.contains("联通")
        || low.contains("网通")
        || low.contains("unicom")
        || low.contains("china169")
        || low.contains("chinaunicom")
        || low.contains("cnc")
        || low.contains("cucc")
        || low.contains("cuii")
        || low.contains("as4837")
        || low.contains("as9929")
    {
        return "联通".into();
    }
    if low.contains("移动")
        || low.contains("mobile")
        || low.contains("cmcc")
        || low.contains("cmnet")
        || low.contains("chinamobile")
        || low.contains("铁通")
        || low.contains("tietong")
        || low.contains("as9808")
        || low.contains("as5604")
    {
        return "移动".into();
    }
    if low.contains("广电") || low.contains("broadcast") || low.contains("cbn") {
        return "广电网".into();
    }
    if low.contains("教育")
        || low.contains("cernet")
        || low.contains("education")
        || low.contains("as4538")
    {
        return "教育网".into();
    }
    String::new()
}

pub fn parse_myip_ipip_net(text: &str) -> Option<UserGeoInfo> {
    let trimmed = text.trim();
    let (_, after_loc) = trimmed
        .split_once("来自于：")
        .or_else(|| trimmed.split_once("来自于:"))?;
    let ip = trimmed
        .split_once("IP：")
        .or_else(|| trimmed.split_once("IP:"))
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .unwrap_or("")
        .trim()
        .to_string();

    let parts: Vec<&str> = after_loc.split_whitespace().collect();
    if parts.is_empty() {
        return None;
    }

    let (province, city, raw_isp) = if parts[0] == "中国" {
        let p = normalize_province(parts.get(1).copied().unwrap_or(""));
        if parts.len() == 3 && !normalize_isp(parts[2]).is_empty() {
            (p.clone(), p, parts[2].to_string())
        } else {
            let c = normalize_city(parts.get(2).copied().unwrap_or(""));
            let isp_raw = if parts.len() > 3 {
                parts[3..].join(" ")
            } else {
                String::new()
            };
            (p, c, isp_raw)
        }
    } else {
        let p = normalize_province(parts[0]);
        let c = normalize_city(parts.get(1).copied().unwrap_or(""));
        let isp_raw = if parts.len() > 2 {
            parts[2..].join(" ")
        } else {
            String::new()
        };
        (p, c, isp_raw)
    };

    let isp = normalize_isp(&raw_isp);
    if province.is_empty() && city.is_empty() && isp.is_empty() {
        return None;
    }
    Some(UserGeoInfo {
        ip,
        province,
        city,
        isp,
        raw_isp,
        source: "myip.ipip.net".into(),
    })
}

/// Detect the user's current public IP region & ISP via lightweight public geo endpoints.
pub async fn detect_user_geo() -> UserGeoInfo {
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .connect_timeout(Duration::from_secs(3))
        .no_proxy()
        .build()
    {
        Ok(c) => c,
        Err(_) => {
            return UserGeoInfo {
                source: "unavailable".into(),
                ..Default::default()
            }
        }
    };

    // 0. myip.ipip.net (CN domestic HTTPS — fast and accurate for local CN province/city/ISP)
    if let Ok(resp) = client.get("https://myip.ipip.net/").send().await {
        if resp.status().is_success() {
            if let Ok(text) = resp.text().await {
                if let Some(parsed) = parse_myip_ipip_net(&text) {
                    return parsed;
                }
            }
        }
    }

    // 1. cip.cc plain text fallback (CN domestic)
    if let Ok(resp) = client
        .get("https://cip.cc/")
        .header("User-Agent", "curl/8.0")
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(text) = resp.text().await {
                let mut info = UserGeoInfo {
                    source: "cip.cc".into(),
                    ..Default::default()
                };
                for raw_line in text.lines() {
                    let line = raw_line.trim();
                    if let Some(v) = line.strip_prefix("IP") {
                        info.ip = v.trim_start_matches([':', ' ']).trim().to_string();
                    } else if let Some(v) = line.strip_prefix("地址") {
                        let parts: Vec<&str> = v
                            .trim_start_matches([':', ' '])
                            .split_whitespace()
                            .collect();
                        if parts.len() >= 2 {
                            info.province = normalize_province(parts[parts.len() - 2]);
                            info.city = normalize_city(parts[parts.len() - 1]);
                        }
                    } else if let Some(v) = line.strip_prefix("运营商") {
                        info.raw_isp = v.trim_start_matches([':', ' ']).trim().to_string();
                        info.isp = normalize_isp(&info.raw_isp);
                    }
                }
                if !info.ip.is_empty() || !info.province.is_empty() {
                    return info;
                }
            }
        }
    }

    // 2. ip-api.com (combines isp + org + as so ISP identity is never lost)
    #[derive(Deserialize)]
    struct IpApiResp {
        #[serde(default)]
        status: String,
        #[serde(default, rename = "regionName")]
        region_name: String,
        #[serde(default)]
        city: String,
        #[serde(default)]
        isp: String,
        #[serde(default)]
        org: String,
        #[serde(default, rename = "as")]
        as_info: String,
        #[serde(default)]
        query: String,
    }
    if let Ok(resp) = client
        .get("http://ip-api.com/json/?lang=zh-CN")
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(d) = resp.json::<IpApiResp>().await {
                if d.status == "success" || !d.query.is_empty() {
                    let combined = [d.isp.as_str(), d.org.as_str(), d.as_info.as_str()]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ");
                    let raw_isp = if !d.isp.is_empty() { d.isp } else { d.org };
                    return UserGeoInfo {
                        ip: d.query,
                        province: normalize_province(&d.region_name),
                        city: normalize_city(&d.city),
                        isp: normalize_isp(&combined),
                        raw_isp,
                        source: "ip-api".into(),
                    };
                }
            }
        }
    }

    // 3. ipwho.is (HTTPS fallback — combines isp + org + domain + ASN)
    #[derive(Deserialize)]
    struct IpWhoConn {
        #[serde(default)]
        asn: Option<u32>,
        #[serde(default)]
        isp: String,
        #[serde(default)]
        org: String,
        #[serde(default)]
        domain: String,
    }
    #[derive(Deserialize)]
    struct IpWhoResp {
        #[serde(default)]
        success: bool,
        #[serde(default)]
        ip: String,
        #[serde(default)]
        region: String,
        #[serde(default)]
        city: String,
        #[serde(default)]
        connection: Option<IpWhoConn>,
    }
    if let Ok(resp) = client.get("https://ipwho.is/?lang=zh-CN").send().await {
        if resp.status().is_success() {
            if let Ok(d) = resp.json::<IpWhoResp>().await {
                if d.success {
                    let (raw_isp, combined, asn) = match d.connection {
                        Some(c) => {
                            let combined = [c.isp.as_str(), c.org.as_str(), c.domain.as_str()]
                                .into_iter()
                                .filter(|s| !s.is_empty())
                                .collect::<Vec<_>>()
                                .join(" ");
                            let raw = if !c.org.is_empty() { c.org } else { c.isp };
                            (raw, combined, c.asn)
                        }
                        None => (String::new(), String::new(), None),
                    };
                    return UserGeoInfo {
                        ip: d.ip,
                        province: normalize_province(&d.region),
                        city: normalize_city(&d.city),
                        isp: normalize_isp_with_asn(&combined, asn),
                        raw_isp,
                        source: "ipwho.is".into(),
                    };
                }
            }
        }
    }

    UserGeoInfo {
        source: "unavailable".into(),
        ..Default::default()
    }
}

/// Rank up to `max_count` official candidate nodes tailored to the user's region and ISP,
/// preferring port 65499 nodes and keeping cross-province same-ISP fallbacks.
pub fn rank_auto_candidates(nodes: &[Node], geo: &UserGeoInfo, max_count: usize) -> Vec<Node> {
    let prov = normalize_province(&geo.province);
    let city = normalize_city(&geo.city);
    let isp = normalize_isp(&geo.isp);

    let mut picked: Vec<Node> = Vec::with_capacity(max_count);
    let mut seen: HashSet<String> = HashSet::new();

    let mut add_capped = |mut list: Vec<Node>, cap: usize| {
        list.sort_by_key(|n| if n.port == 65499 { 0u8 } else { 1u8 });
        let mut added = 0usize;
        for n in list {
            if picked.len() >= max_count || added >= cap {
                break;
            }
            if seen.insert(n.id.clone()) {
                picked.push(n);
                added += 1;
            }
        }
    };

    if !city.is_empty() && !isp.is_empty() {
        add_capped(
            nodes
                .iter()
                .filter(|n| n.city == city && n.isp == isp)
                .cloned()
                .collect(),
            6,
        );
    }
    if !prov.is_empty() && !isp.is_empty() {
        add_capped(
            nodes
                .iter()
                .filter(|n| n.province == prov && n.isp == isp)
                .cloned()
                .collect(),
            6,
        );
    }
    if !prov.is_empty() {
        add_capped(
            nodes
                .iter()
                .filter(|n| n.province == prov)
                .cloned()
                .collect(),
            5,
        );
    }

    let major_provs = [
        "广东", "浙江", "上海", "江苏", "福建", "北京", "湖北", "四川", "山东", "河南", "天津",
        "江西", "湖南", "广西", "海南", "云南", "辽宁",
    ];
    if !isp.is_empty() {
        for mp in major_provs {
            add_capped(
                nodes
                    .iter()
                    .filter(|n| n.province == mp && n.isp == isp)
                    .cloned()
                    .collect(),
                1,
            );
        }
    }
    for mp in major_provs {
        add_capped(
            nodes.iter().filter(|n| n.province == mp).cloned().collect(),
            1,
        );
    }
    add_capped(nodes.to_vec(), max_count);
    picked.truncate(max_count);
    picked
}

/// Automatically select the optimal low-latency reachable official node matched to user geo/ISP.
pub async fn auto_select_best_node(
    nodes: &[Node],
    geo_override: Option<UserGeoInfo>,
    cancel: CancellationToken,
) -> AutoSelectResult {
    let geo = match geo_override {
        Some(g) => g,
        None => detect_user_geo().await,
    };

    let candidates = rank_auto_candidates(nodes, &geo, 28);
    if candidates.is_empty() {
        return AutoSelectResult {
            geo,
            best_node: None,
            best_latency_ms: None,
            candidates: Vec::new(),
            probes: Vec::new(),
        };
    }

    let summary = run_batch_latency(
        Uuid::new_v4().to_string(),
        candidates.clone(),
        28,
        Duration::from_millis(1800),
        cancel,
        false,
        |_| {},
    )
    .await;

    let by_id: HashMap<String, Node> = candidates
        .iter()
        .map(|n| (n.id.clone(), n.clone()))
        .collect();

    let mut reachable: Vec<(Node, f64)> = summary
        .results
        .values()
        .filter(|r| r.status == BatchNodeStatus::Ok)
        .filter_map(|r| {
            let lat = r.latency_ms?;
            let node = by_id.get(&r.node_id)?.clone();
            Some((node, lat))
        })
        .collect();

    let probes_vec: Vec<BatchNodeResult> = summary.results.into_values().collect();

    if reachable.is_empty() {
        return AutoSelectResult {
            geo,
            best_node: candidates.first().cloned(),
            best_latency_ms: None,
            candidates: candidates.into_iter().take(12).collect(),
            probes: probes_vec,
        };
    }

    reachable.sort_by(|a, b| a.1.total_cmp(&b.1));
    let fastest = reachable[0].1;
    let prov = normalize_province(&geo.province);
    let city = normalize_city(&geo.city);
    let isp = normalize_isp(&geo.isp);

    reachable.sort_by(|a, b| {
        let score = |(n, ms): &(Node, f64)| -> f64 {
            if *ms > fastest + 80.0 {
                return *ms + 80.0;
            }
            let mut bonus = 0.0;
            if !isp.is_empty() && n.isp == isp {
                bonus -= 25.0;
            }
            if !prov.is_empty() && n.province == prov {
                bonus -= 10.0;
            }
            if !city.is_empty() && n.city == city {
                bonus -= 6.0;
            }
            *ms + bonus
        };
        score(a).total_cmp(&score(b))
    });

    let (best_node, best_lat) = reachable[0].clone();
    let ordered: Vec<Node> = reachable.into_iter().take(12).map(|(n, _)| n).collect();

    AutoSelectResult {
        geo,
        best_node: Some(best_node),
        best_latency_ms: Some(best_lat),
        candidates: ordered,
        probes: probes_vec,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_cn_en_provinces_and_isps() {
        assert_eq!(normalize_province("广东省"), "广东");
        assert_eq!(normalize_province("Guangdong"), "广东");
        assert_eq!(normalize_province("北京市"), "北京");
        assert_eq!(
            normalize_isp("CNC Group CHINA169 Guangdong Province Network"),
            "联通"
        );
        assert_eq!(normalize_isp("China Telecom CHINANET"), "电信");
        assert_eq!(normalize_isp("China Mobile CMNET"), "移动");
        assert_eq!(
            normalize_isp_with_asn(
                "No.31,Jin-rong Street CHINANET jiangsu province network chinatelecom.cn",
                Some(4134)
            ),
            "电信"
        );
        assert_eq!(
            normalize_isp_with_asn("No.31,Jin-rong Street", Some(4134)),
            "电信"
        );
        assert_eq!(normalize_isp_with_asn("Unknown", Some(4837)), "联通");
        assert_eq!(normalize_isp_with_asn("Unknown", Some(9808)), "移动");
    }

    #[test]
    fn parses_myip_ipip_net_formats() {
        let g1 = parse_myip_ipip_net("当前 IP：120.87.34.8  来自于：中国 广东 韶关  联通").unwrap();
        assert_eq!(g1.ip, "120.87.34.8");
        assert_eq!(g1.province, "广东");
        assert_eq!(g1.city, "韶关");
        assert_eq!(g1.isp, "联通");

        let g2 = parse_myip_ipip_net("当前 IP：1.2.3.4 来自于：中国 上海 电信").unwrap();
        assert_eq!(g2.province, "上海");
        assert_eq!(g2.city, "上海");
        assert_eq!(g2.isp, "电信");
    }

    #[test]
    fn ranks_same_city_same_isp_port_65499_first() {
        let nodes = vec![
            Node {
                id: "1".into(),
                ip: "1.1.1.1".into(),
                port: 9443,
                name: "深圳联通2".into(),
                province: "广东".into(),
                city: "深圳".into(),
                isp: "联通".into(),
            },
            Node {
                id: "2".into(),
                ip: "1.1.1.2".into(),
                port: 65499,
                name: "深圳联通".into(),
                province: "广东".into(),
                city: "深圳".into(),
                isp: "联通".into(),
            },
            Node {
                id: "3".into(),
                ip: "1.1.1.3".into(),
                port: 65499,
                name: "广州联通".into(),
                province: "广东".into(),
                city: "广州".into(),
                isp: "联通".into(),
            },
        ];
        let geo = UserGeoInfo {
            province: "广东省".into(),
            city: "深圳市".into(),
            isp: "CHINA169".into(),
            ..Default::default()
        };
        let ranked = rank_auto_candidates(&nodes, &geo, 5);
        assert_eq!(ranked[0].name, "深圳联通");
        assert_eq!(ranked[1].name, "深圳联通2");
        assert_eq!(ranked[2].name, "广州联通");
    }
}
