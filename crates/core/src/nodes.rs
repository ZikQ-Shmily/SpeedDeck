use crate::error::{Result, SpeedDeckError};
use chrono::{DateTime, Utc};
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, USER_AGENT};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

/// Sole authorized upstream node catalog URL maintained by ZikQ-Shmily.
pub const OFFICIAL_NODE_LIST_URL: &str =
    "https://raw.githubusercontent.com/ZikQ-Shmily/speedtaier-ios/main/serverlist_decrypted.json";

/// Compile-time snapshot embedded from `resources/nodes.json` (sourced from `ZikQ-Shmily/speedtaier-ios`).
pub const EMBEDDED_NODES_JSON: &str = include_str!("../../../resources/nodes.json");

fn deserialize_port<'de, D>(deserializer: D) -> std::result::Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum PortValue {
        String(String),
        Number(u64),
    }

    match PortValue::deserialize(deserializer)? {
        PortValue::String(s) => Ok(s),
        PortValue::Number(n) => Ok(n.to_string()),
    }
}

/// Raw JSON entry schema matching `ZikQ-Shmily/speedtaier-ios/serverlist_decrypted.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct RawNode {
    #[serde(default)]
    pub ip: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_port")]
    pub port: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub p: Option<String>,
    #[serde(default)]
    pub c: Option<String>,
    #[serde(default)]
    pub o: Option<String>,
}

fn deserialize_opt_port<'de, D>(deserializer: D) -> std::result::Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OptPort {
        Some(#[serde(deserialize_with = "deserialize_port")] String),
        Null,
    }
    match Option::<OptPort>::deserialize(deserializer)? {
        Some(OptPort::Some(s)) => Ok(Some(s)),
        _ => Ok(None),
    }
}

/// Validated, normalized speedtest node.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Node {
    /// Deterministic validated identifier (`sd_<12-hex>`) derived from `(ip, port)`.
    pub id: String,
    pub ip: String,
    pub port: u16,
    pub name: String,
    pub province: String,
    pub city: String,
    pub isp: String,
}

impl Node {
    pub fn make_id(ip: &str, port: u16) -> String {
        let mut hasher = Sha256::new();
        hasher.update(format!("{ip}:{port}").as_bytes());
        let digest = hex::encode(hasher.finalize());
        format!("sd_{}", &digest[..12])
    }

    pub fn addr_string(&self) -> String {
        if self.ip.contains(':') {
            format!("[{}]:{}", self.ip, self.port)
        } else {
            format!("{}:{}", self.ip, self.port)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeSourceMode {
    Online,
    Cached,
    EmbeddedSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeCatalogMeta {
    pub total_nodes: usize,
    pub province_count: usize,
    pub isp_count: usize,
    pub provinces: Vec<String>,
    pub isps: Vec<String>,
    pub last_updated_at: Option<DateTime<Utc>>,
    pub last_checked_at: Option<DateTime<Utc>>,
    pub source_url: String,
    pub source_mode: NodeSourceMode,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub sha256: String,
    pub can_rollback: bool,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NodeFilter {
    pub province: Option<String>,
    pub city: Option<String>,
    pub isp: Option<String>,
    pub keyword: Option<String>,
    pub favorites_only: bool,
}

#[derive(Debug, Clone)]
pub struct ValidationPolicy {
    /// Minimum valid node count required to accept a catalog update.
    pub min_nodes: usize,
    /// Maximum tolerated fraction of malformed rows (0.0..=1.0).
    pub max_invalid_ratio: f64,
    /// Minimum allowed ratio of new_count / prev_count when prev_count >= min_prev_for_anomaly.
    pub min_count_ratio: f64,
    /// Maximum allowed ratio of new_count / prev_count when prev_count >= min_prev_for_anomaly.
    pub max_count_ratio: f64,
    /// Minimum overlap ratio of (ip, port) with previous snapshot to avoid massive address shift.
    pub min_overlap_ratio: f64,
    /// Previous node count threshold above which anomaly & churn checks activate.
    pub min_prev_for_anomaly: usize,
    /// Whether to reject duplicate entries strictly (if false, duplicates are deduplicated and reported).
    pub reject_duplicates: bool,
    /// Allow non-public/loopback IPs (STRICTLY for local mock-server unit tests only!).
    pub allow_local_ips: bool,
}

impl Default for ValidationPolicy {
    fn default() -> Self {
        Self {
            min_nodes: 20,
            max_invalid_ratio: 0.10,
            min_count_ratio: 0.50,
            max_count_ratio: 3.00,
            min_overlap_ratio: 0.20,
            min_prev_for_anomaly: 50,
            reject_duplicates: false,
            allow_local_ips: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationReport {
    pub raw_count: usize,
    pub valid_count: usize,
    pub duplicate_count: usize,
    pub invalid_count: usize,
    pub warnings: Vec<String>,
}

/// Strictly verify that an IP address is a globally routable public address.
/// Blocks loopback, RFC1918 private, link-local, CGNAT (100.64/10), unspecified,
/// broadcast, multicast, documentation, and benchmark ranges.
pub fn is_allowed_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => is_public_ipv6(v6),
    }
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    if ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
    {
        return false;
    }
    // 0.0.0.0/8 ("this network")
    if o[0] == 0 {
        return false;
    }
    // 100.64.0.0/10 (Shared Address Space / CGNAT)
    if o[0] == 100 && (o[1] & 0b1100_0000) == 64 {
        return false;
    }
    // 192.0.0.0/24 (IETF Protocol Assignments)
    if o[0] == 192 && o[1] == 0 && o[2] == 0 {
        return false;
    }
    // 198.18.0.0/15 (Benchmarking)
    if o[0] == 198 && (o[1] == 18 || o[1] == 19) {
        return false;
    }
    // 240.0.0.0/4 (Reserved for future use)
    if o[0] >= 240 {
        return false;
    }
    true
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
        return false;
    }
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_ipv4(v4);
    }
    let segs = ip.segments();
    // Unique local (fc00::/7)
    if (segs[0] & 0xfe00) == 0xfc00 {
        return false;
    }
    // Link-local unicast (fe80::/10)
    if (segs[0] & 0xffc0) == 0xfe80 {
        return false;
    }
    // Documentation (2001:db8::/32)
    if segs[0] == 0x2001 && segs[1] == 0x0db8 {
        return false;
    }
    // Global unicast is 2000::/3
    (segs[0] & 0xe000) == 0x2000
}

fn infer_isp(raw_isp: Option<&str>, name: &str) -> String {
    let trimmed = raw_isp.unwrap_or("").trim();
    if !trimmed.is_empty() {
        return trimmed.to_string();
    }
    if name.contains("电信") {
        "电信".to_string()
    } else if name.contains("联通") {
        "联通".to_string()
    } else if name.contains("移动") {
        "移动".to_string()
    } else if name.contains("广电") {
        "广电网".to_string()
    } else if name.contains("教育") {
        "教育网".to_string()
    } else {
        "其他".to_string()
    }
}

/// Validate and normalize raw JSON node list against schema, IP safety, deduplication,
/// count anomaly, and massive address-churn checks.
pub fn validate_and_normalize_nodes(
    raw_json: &str,
    previous: Option<&[Node]>,
    policy: &ValidationPolicy,
) -> Result<(Vec<Node>, ValidationReport)> {
    let trimmed = raw_json.trim();
    if trimmed.is_empty() {
        return Err(SpeedDeckError::NodeValidation("节点文件为空".into()));
    }
    if !trimmed.starts_with('[') || !trimmed.ends_with(']') {
        return Err(SpeedDeckError::NodeValidation(
            "节点文件不完整或不是有效的 JSON 数组".into(),
        ));
    }

    let raw_nodes: Vec<RawNode> = serde_json::from_str(trimmed)
        .map_err(|e| SpeedDeckError::NodeValidation(format!("JSON 格式错误或文件损坏: {e}")))?;

    if raw_nodes.is_empty() {
        return Err(SpeedDeckError::NodeValidation("节点列表为空数组".into()));
    }

    let raw_count = raw_nodes.len();
    let mut valid_nodes = Vec::with_capacity(raw_count);
    let mut seen_endpoints: HashSet<(String, u16)> = HashSet::with_capacity(raw_count);
    let mut duplicate_count = 0usize;
    let mut invalid_count = 0usize;
    let mut warnings = Vec::new();

    for (idx, item) in raw_nodes.into_iter().enumerate() {
        let ip_str = match item.ip.as_deref().map(str::trim) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => {
                invalid_count += 1;
                if warnings.len() < 10 {
                    warnings.push(format!("第 {} 项缺少 ip 字段", idx + 1));
                }
                continue;
            }
        };

        let parsed_ip: IpAddr = match ip_str.parse() {
            Ok(ip) => ip,
            Err(_) => {
                invalid_count += 1;
                if warnings.len() < 10 {
                    warnings.push(format!("第 {} 项 IP 格式无效: {ip_str}", idx + 1));
                }
                continue;
            }
        };

        if !policy.allow_local_ips && !is_allowed_public_ip(parsed_ip) {
            invalid_count += 1;
            if warnings.len() < 10 {
                warnings.push(format!(
                    "第 {} 项包含禁止的内网/回环/保留地址: {ip_str}",
                    idx + 1
                ));
            }
            continue;
        }

        let port_str = match item.port.as_deref().map(str::trim) {
            Some(s) if !s.is_empty() => s,
            _ => {
                invalid_count += 1;
                if warnings.len() < 10 {
                    warnings.push(format!("第 {} 项缺少 port 字段", idx + 1));
                }
                continue;
            }
        };

        let port: u16 = match port_str.parse::<u16>() {
            Ok(p) if p >= 1 => p,
            _ => {
                invalid_count += 1;
                if warnings.len() < 10 {
                    warnings.push(format!(
                        "第 {} 项端口超出有效范围 (1-65535): {port_str}",
                        idx + 1
                    ));
                }
                continue;
            }
        };

        let name = match item.name.as_deref().map(str::trim) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => {
                invalid_count += 1;
                if warnings.len() < 10 {
                    warnings.push(format!("第 {} 项缺少 name 字段", idx + 1));
                }
                continue;
            }
        };

        let province = match item.p.as_deref().map(str::trim) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => {
                invalid_count += 1;
                if warnings.len() < 10 {
                    warnings.push(format!("第 {} 项缺少省份 p 字段", idx + 1));
                }
                continue;
            }
        };

        let city = match item.c.as_deref().map(str::trim) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => {
                invalid_count += 1;
                if warnings.len() < 10 {
                    warnings.push(format!("第 {} 项缺少城市 c 字段", idx + 1));
                }
                continue;
            }
        };

        let canonical_ip = parsed_ip.to_string();
        if !seen_endpoints.insert((canonical_ip.clone(), port)) {
            duplicate_count += 1;
            if warnings.len() < 10 {
                warnings.push(format!("检测到重复节点 {canonical_ip}:{port} ({name})"));
            }
            continue;
        }

        let isp = infer_isp(item.o.as_deref(), &name);
        let id = Node::make_id(&canonical_ip, port);

        valid_nodes.push(Node {
            id,
            ip: canonical_ip,
            port,
            name,
            province,
            city,
            isp,
        });
    }

    if policy.reject_duplicates && duplicate_count > 0 {
        return Err(SpeedDeckError::NodeValidation(format!(
            "检测到 {duplicate_count} 个重复节点，已拒绝替换"
        )));
    }

    let invalid_ratio = invalid_count as f64 / raw_count as f64;
    if invalid_count > 0 && invalid_ratio > policy.max_invalid_ratio {
        return Err(SpeedDeckError::NodeValidation(format!(
            "无效节点比例过高 ({invalid_count}/{raw_count}，{:.1}%)：{}",
            invalid_ratio * 100.0,
            warnings.first().cloned().unwrap_or_default()
        )));
    }

    if valid_nodes.len() < policy.min_nodes {
        return Err(SpeedDeckError::NodeValidation(format!(
            "有效节点数量过少（仅 {} 个，最低要求 {} 个）",
            valid_nodes.len(),
            policy.min_nodes
        )));
    }

    // Anomaly checks compared against previous valid catalog
    if let Some(prev) = previous {
        if prev.len() >= policy.min_prev_for_anomaly {
            let ratio = valid_nodes.len() as f64 / prev.len() as f64;
            if ratio < policy.min_count_ratio || ratio > policy.max_count_ratio {
                return Err(SpeedDeckError::NodeValidation(format!(
                    "节点数量变动异常（原 {} 个 -> 新 {} 个，比例 {:.2}x），已保留上一份有效节点库",
                    prev.len(),
                    valid_nodes.len(),
                    ratio
                )));
            }

            let prev_set: HashSet<(&str, u16)> =
                prev.iter().map(|n| (n.ip.as_str(), n.port)).collect();
            let overlap = valid_nodes
                .iter()
                .filter(|n| prev_set.contains(&(n.ip.as_str(), n.port)))
                .count();
            let overlap_ratio = overlap as f64 / prev.len() as f64;
            if overlap_ratio < policy.min_overlap_ratio {
                return Err(SpeedDeckError::NodeValidation(format!(
                    "检测到大规模节点地址变动（重合率仅 {:.1}%，低于阈值 {:.0}%），已保留上一份有效节点库",
                    overlap_ratio * 100.0,
                    policy.min_overlap_ratio * 100.0
                )));
            }
        }
    }

    let report = ValidationReport {
        raw_count,
        valid_count: valid_nodes.len(),
        duplicate_count,
        invalid_count,
        warnings,
    };

    Ok((valid_nodes, report))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedCatalogEnvelope {
    source_url: String,
    etag: Option<String>,
    last_modified: Option<String>,
    fetched_at: DateTime<Utc>,
    last_checked_at: DateTime<Utc>,
    sha256: String,
    raw_json: String,
}

#[derive(Debug, Clone)]
struct CatalogState {
    nodes: Vec<Node>,
    index_by_id: HashMap<String, usize>,
    source_mode: NodeSourceMode,
    etag: Option<String>,
    last_modified: Option<String>,
    last_updated_at: Option<DateTime<Utc>>,
    last_checked_at: Option<DateTime<Utc>>,
    sha256: String,
    last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshOutcome {
    pub updated: bool,
    pub not_modified: bool,
    pub total_nodes: usize,
    pub message: String,
    pub meta: NodeCatalogMeta,
}

/// Manages node catalog loading, local cache, conditional HTTP refresh,
/// atomic replacement, validation, and rollback.
pub struct NodeManager {
    data_dir: PathBuf,
    source_url: String,
    policy: ValidationPolicy,
    http: reqwest::Client,
    state: Arc<RwLock<CatalogState>>,
}

impl NodeManager {
    pub fn new(data_dir: impl AsRef<Path>) -> Result<Self> {
        Self::with_options(
            data_dir,
            OFFICIAL_NODE_LIST_URL.to_string(),
            ValidationPolicy::default(),
        )
    }

    pub fn with_options(
        data_dir: impl AsRef<Path>,
        source_url: String,
        policy: ValidationPolicy,
    ) -> Result<Self> {
        let nodes_dir = data_dir.as_ref().join("nodes");
        std::fs::create_dir_all(&nodes_dir)?;

        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| SpeedDeckError::Network(e.to_string()))?;

        let state = Self::load_initial_state(&nodes_dir, &policy)?;

        Ok(Self {
            data_dir: nodes_dir,
            source_url,
            policy,
            http,
            state: Arc::new(RwLock::new(state)),
        })
    }

    fn current_cache_path(&self) -> PathBuf {
        self.data_dir.join("nodes_current.json")
    }

    fn previous_cache_path(&self) -> PathBuf {
        self.data_dir.join("nodes_previous.json")
    }

    fn load_initial_state(nodes_dir: &Path, policy: &ValidationPolicy) -> Result<CatalogState> {
        let current_path = nodes_dir.join("nodes_current.json");
        if current_path.exists() {
            if let Ok(content) = std::fs::read_to_string(&current_path) {
                if let Ok(env) = serde_json::from_str::<CachedCatalogEnvelope>(&content) {
                    if let Ok((nodes, _)) =
                        validate_and_normalize_nodes(&env.raw_json, None, policy)
                    {
                        return Ok(Self::build_state(
                            nodes,
                            NodeSourceMode::Cached,
                            env.etag,
                            env.last_modified,
                            Some(env.fetched_at),
                            Some(env.last_checked_at),
                            env.sha256,
                            None,
                        ));
                    }
                }
            }
        }

        // Fall back to compile-time embedded snapshot
        let mut embedded_policy = policy.clone();
        embedded_policy.min_nodes = 1;
        let (nodes, _) = validate_and_normalize_nodes(EMBEDDED_NODES_JSON, None, &embedded_policy)?;
        let sha256 = sha256_hex(EMBEDDED_NODES_JSON);
        Ok(Self::build_state(
            nodes,
            NodeSourceMode::EmbeddedSnapshot,
            None,
            None,
            None,
            None,
            sha256,
            None,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn build_state(
        nodes: Vec<Node>,
        source_mode: NodeSourceMode,
        etag: Option<String>,
        last_modified: Option<String>,
        last_updated_at: Option<DateTime<Utc>>,
        last_checked_at: Option<DateTime<Utc>>,
        sha256: String,
        last_error: Option<String>,
    ) -> CatalogState {
        let index_by_id = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.clone(), i))
            .collect();
        CatalogState {
            nodes,
            index_by_id,
            source_mode,
            etag,
            last_modified,
            last_updated_at,
            last_checked_at,
            sha256,
            last_error,
        }
    }

    pub async fn all_nodes(&self) -> Vec<Node> {
        self.state.read().await.nodes.clone()
    }

    pub async fn get_by_id(&self, id: &str) -> Option<Node> {
        let guard = self.state.read().await;
        guard
            .index_by_id
            .get(id)
            .and_then(|&idx| guard.nodes.get(idx))
            .cloned()
    }

    pub async fn get_by_ids(&self, ids: &[String]) -> Vec<Node> {
        let guard = self.state.read().await;
        let mut seen = HashSet::new();
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if seen.insert(id.as_str()) {
                if let Some(&idx) = guard.index_by_id.get(id) {
                    if let Some(node) = guard.nodes.get(idx) {
                        out.push(node.clone());
                    }
                }
            }
        }
        out
    }

    pub async fn filter_nodes(
        &self,
        filter: &NodeFilter,
        favorite_ids: Option<&HashSet<String>>,
    ) -> Vec<Node> {
        let guard = self.state.read().await;
        let kw = filter
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase());

        guard
            .nodes
            .iter()
            .filter(|n| {
                if filter.favorites_only {
                    match favorite_ids {
                        Some(favs) if favs.contains(&n.id) => {}
                        _ => return false,
                    }
                }
                if let Some(p) = filter
                    .province
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if n.province != p && !n.province.contains(p) {
                        return false;
                    }
                }
                if let Some(c) = filter
                    .city
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if n.city != c && !n.city.contains(c) {
                        return false;
                    }
                }
                if let Some(o) = filter
                    .isp
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if n.isp != o && !n.isp.contains(o) {
                        return false;
                    }
                }
                if let Some(ref k) = kw {
                    let matched = n.name.to_lowercase().contains(k)
                        || n.province.to_lowercase().contains(k)
                        || n.city.to_lowercase().contains(k)
                        || n.isp.to_lowercase().contains(k)
                        || n.ip.to_lowercase().contains(k)
                        || n.port.to_string().contains(k);
                    if !matched {
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect()
    }

    pub async fn metadata(&self) -> NodeCatalogMeta {
        let guard = self.state.read().await;
        let provinces: Vec<String> = guard
            .nodes
            .iter()
            .map(|n| n.province.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let isps: Vec<String> = guard
            .nodes
            .iter()
            .map(|n| n.isp.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        NodeCatalogMeta {
            total_nodes: guard.nodes.len(),
            province_count: provinces.len(),
            isp_count: isps.len(),
            provinces,
            isps,
            last_updated_at: guard.last_updated_at,
            last_checked_at: guard.last_checked_at,
            source_url: self.source_url.clone(),
            source_mode: guard.source_mode,
            etag: guard.etag.clone(),
            last_modified: guard.last_modified.clone(),
            sha256: guard.sha256.clone(),
            can_rollback: self.previous_cache_path().exists(),
            last_error: guard.last_error.clone(),
        }
    }

    pub async fn is_refresh_due(&self, interval_hours: u64) -> bool {
        let guard = self.state.read().await;
        match guard.last_checked_at {
            None => true,
            Some(ts) => {
                let elapsed = Utc::now().signed_duration_since(ts);
                elapsed.num_seconds() >= (interval_hours.max(1) as i64) * 3600
            }
        }
    }

    /// Check upstream node list using conditional HTTP headers (`ETag` / `Last-Modified`),
    /// validate before replacing, and atomically rotate cache files.
    pub async fn refresh(&self, force: bool) -> Result<RefreshOutcome> {
        let (prev_nodes, prev_etag, prev_last_mod, prev_sha256) = {
            let guard = self.state.read().await;
            (
                guard.nodes.clone(),
                guard.etag.clone(),
                guard.last_modified.clone(),
                guard.sha256.clone(),
            )
        };

        let mut req = self.http.get(&self.source_url).header(
            USER_AGENT,
            format!("SpeedDeck/{}", env!("CARGO_PKG_VERSION")),
        );

        if !force {
            if let Some(ref etag) = prev_etag {
                req = req.header(IF_NONE_MATCH, etag);
            }
            if let Some(ref lm) = prev_last_mod {
                req = req.header(IF_MODIFIED_SINCE, lm);
            }
        }

        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                let msg = format!("下载节点库失败（已保留现有有效节点库）: {e}");
                self.record_error(msg.clone()).await;
                return Err(SpeedDeckError::Network(msg));
            }
        };

        let now = Utc::now();

        if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
            {
                let mut guard = self.state.write().await;
                guard.last_checked_at = Some(now);
                guard.last_error = None;
            }
            let meta = self.metadata().await;
            return Ok(RefreshOutcome {
                updated: false,
                not_modified: true,
                total_nodes: meta.total_nodes,
                message: "节点库已是最新（HTTP 304 未变更）".into(),
                meta,
            });
        }

        if !resp.status().is_success() {
            let msg = format!(
                "上游节点源返回异常状态 HTTP {}（已保留现有有效节点库）",
                resp.status().as_u16()
            );
            self.record_error(msg.clone()).await;
            return Err(SpeedDeckError::Network(msg));
        }

        let new_etag = resp
            .headers()
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string);
        let new_last_mod = resp
            .headers()
            .get(LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string);

        let body = match resp.text().await {
            Ok(t) => t,
            Err(e) => {
                let msg = format!("读取节点响应失败（已保留现有有效节点库）: {e}");
                self.record_error(msg.clone()).await;
                return Err(SpeedDeckError::Network(msg));
            }
        };

        let new_sha256 = sha256_hex(&body);
        if new_sha256 == prev_sha256 && !force {
            {
                let mut guard = self.state.write().await;
                guard.last_checked_at = Some(now);
                guard.etag = new_etag.or(guard.etag.clone());
                guard.last_modified = new_last_mod.or(guard.last_modified.clone());
                guard.last_error = None;
                if guard.source_mode == NodeSourceMode::EmbeddedSnapshot {
                    guard.source_mode = NodeSourceMode::Online;
                    guard.last_updated_at = Some(now);
                }
            }
            // Write initial cache if we previously only had embedded snapshot
            if !self.current_cache_path().exists() {
                let env = CachedCatalogEnvelope {
                    source_url: self.source_url.clone(),
                    etag: self.state.read().await.etag.clone(),
                    last_modified: self.state.read().await.last_modified.clone(),
                    fetched_at: now,
                    last_checked_at: now,
                    sha256: new_sha256,
                    raw_json: body,
                };
                let _ = self.write_cache_atomic(&env);
            }
            let meta = self.metadata().await;
            return Ok(RefreshOutcome {
                updated: false,
                not_modified: true,
                total_nodes: meta.total_nodes,
                message: "节点库内容未变化，跳过重复写入".into(),
                meta,
            });
        }

        // Validate against previous valid nodes before replacing
        let (validated_nodes, report) =
            match validate_and_normalize_nodes(&body, Some(&prev_nodes), &self.policy) {
                Ok(ok) => ok,
                Err(e) => {
                    self.record_error(e.to_string()).await;
                    return Err(e);
                }
            };

        let envelope = CachedCatalogEnvelope {
            source_url: self.source_url.clone(),
            etag: new_etag.clone(),
            last_modified: new_last_mod.clone(),
            fetched_at: now,
            last_checked_at: now,
            sha256: new_sha256.clone(),
            raw_json: body,
        };

        self.write_cache_atomic(&envelope)?;

        let new_count = validated_nodes.len();
        {
            let mut guard = self.state.write().await;
            *guard = Self::build_state(
                validated_nodes,
                NodeSourceMode::Online,
                new_etag,
                new_last_mod,
                Some(now),
                Some(now),
                new_sha256,
                None,
            );
        }

        let meta = self.metadata().await;
        let msg = if report.duplicate_count > 0 || report.invalid_count > 0 {
            format!(
                "已更新至 {} 个有效节点（过滤 {} 个无效、{} 个重复）",
                new_count, report.invalid_count, report.duplicate_count
            )
        } else {
            format!("节点库已更新，共 {new_count} 个有效节点")
        };

        Ok(RefreshOutcome {
            updated: true,
            not_modified: false,
            total_nodes: new_count,
            message: msg,
            meta,
        })
    }

    /// Restore the previous valid node cache snapshot.
    pub async fn rollback(&self) -> Result<NodeCatalogMeta> {
        let prev_path = self.previous_cache_path();
        if !prev_path.exists() {
            return Err(SpeedDeckError::RollbackUnavailable(
                "没有可回滚的历史节点快照".into(),
            ));
        }

        let content = std::fs::read_to_string(&prev_path)?;
        let env: CachedCatalogEnvelope = serde_json::from_str(&content)?;
        let (nodes, _) = validate_and_normalize_nodes(&env.raw_json, None, &self.policy)?;

        // Swap current and previous atomically
        let current_path = self.current_cache_path();
        let tmp_path = self.data_dir.join("nodes_rollback.tmp");
        std::fs::write(&tmp_path, &content)?;
        if current_path.exists() {
            let _ = std::fs::copy(&current_path, &prev_path);
        }
        std::fs::rename(&tmp_path, &current_path)?;

        {
            let mut guard = self.state.write().await;
            *guard = Self::build_state(
                nodes,
                NodeSourceMode::Cached,
                env.etag,
                env.last_modified,
                Some(env.fetched_at),
                Some(env.last_checked_at),
                env.sha256,
                None,
            );
        }

        Ok(self.metadata().await)
    }

    /// Clear local cache files and reload from compile-time embedded snapshot.
    pub async fn clear_cache(&self) -> Result<NodeCatalogMeta> {
        let _ = std::fs::remove_file(self.current_cache_path());
        let _ = std::fs::remove_file(self.previous_cache_path());
        let state = Self::load_initial_state(&self.data_dir, &self.policy)?;
        {
            let mut guard = self.state.write().await;
            *guard = state;
        }
        Ok(self.metadata().await)
    }

    async fn record_error(&self, err: String) {
        let mut guard = self.state.write().await;
        guard.last_checked_at = Some(Utc::now());
        guard.last_error = Some(err);
    }

    fn write_cache_atomic(&self, envelope: &CachedCatalogEnvelope) -> Result<()> {
        let current_path = self.current_cache_path();
        let previous_path = self.previous_cache_path();
        let tmp_path = self
            .data_dir
            .join(format!("nodes_current.{}.tmp", uuid::Uuid::new_v4()));

        let serialized = serde_json::to_vec(envelope)?;
        {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp_path)?;
            f.write_all(&serialized)?;
            f.sync_all()?;
        }

        if current_path.exists() {
            let _ = std::fs::copy(&current_path, &previous_path);
        }
        std::fs::rename(&tmp_path, &current_path)?;
        Ok(())
    }
}

fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}
