use crate::error::{Result, SpeedDeckError};
use crate::units::SpeedUnit;
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TestMode {
    #[default]
    Full,
    DownloadOnly,
    UploadOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeedTestConfig {
    pub download_threads: usize,
    pub upload_threads: usize,
    pub duration_secs: u64,
    pub warmup_secs: u64,
    pub connect_timeout_secs: u64,
    pub latency_count: u32,
    pub batch_concurrency: usize,
    pub mode: TestMode,
    pub bandwidth_hint_mbps: u32,
    pub max_traffic_mb: Option<u64>,
}

impl Default for SpeedTestConfig {
    fn default() -> Self {
        Self {
            download_threads: 8,
            upload_threads: 4,
            duration_secs: 8,
            warmup_secs: 2,
            connect_timeout_secs: 5,
            latency_count: 6,
            batch_concurrency: 32,
            mode: TestMode::Full,
            bandwidth_hint_mbps: 200,
            max_traffic_mb: None,
        }
    }
}

impl SpeedTestConfig {
    pub fn validate(&self) -> Result<()> {
        if !(1..=32).contains(&self.download_threads) {
            return Err(SpeedDeckError::InvalidConfig(
                "下载线程数需在 1-32 之间".into(),
            ));
        }
        if !(1..=32).contains(&self.upload_threads) {
            return Err(SpeedDeckError::InvalidConfig(
                "上传线程数需在 1-32 之间".into(),
            ));
        }
        if !(1..=60).contains(&self.duration_secs) {
            return Err(SpeedDeckError::InvalidConfig(
                "测速持续时间需在 1-60 秒之间".into(),
            ));
        }
        if self.warmup_secs > 15 {
            return Err(SpeedDeckError::InvalidConfig(
                "预热时间不能超过 15 秒".into(),
            ));
        }
        if !(1..=30).contains(&self.connect_timeout_secs) {
            return Err(SpeedDeckError::InvalidConfig(
                "连接超时需在 1-30 秒之间".into(),
            ));
        }
        if !(1..=20).contains(&self.latency_count) {
            return Err(SpeedDeckError::InvalidConfig(
                "延迟探测次数需在 1-20 之间".into(),
            ));
        }
        if !(1..=128).contains(&self.batch_concurrency) {
            return Err(SpeedDeckError::InvalidConfig(
                "批量测延迟并发数需在 1-128 之间".into(),
            ));
        }
        Ok(())
    }

    pub fn clamped(mut self) -> Self {
        self.download_threads = self.download_threads.clamp(1, 32);
        self.upload_threads = self.upload_threads.clamp(1, 32);
        self.duration_secs = self.duration_secs.clamp(1, 60);
        self.warmup_secs = self.warmup_secs.min(15);
        self.connect_timeout_secs = self.connect_timeout_secs.clamp(1, 30);
        self.latency_count = self.latency_count.clamp(1, 20);
        self.batch_concurrency = self.batch_concurrency.clamp(1, 128);
        self.bandwidth_hint_mbps = self.bandwidth_hint_mbps.clamp(10, 10000);
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: ThemeMode,
    pub speed_unit: SpeedUnit,
    pub locale: String,
    pub auto_refresh_nodes: bool,
    pub node_refresh_interval_hours: u64,
    pub hide_ip_in_export: bool,
    pub device_id: String,
    pub test_config: SpeedTestConfig,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            speed_unit: SpeedUnit::Mbps,
            locale: "zh-CN".to_string(),
            auto_refresh_nodes: true,
            node_refresh_interval_hours: 6,
            hide_ip_in_export: true,
            device_id: generate_device_id(),
            test_config: SpeedTestConfig::default(),
        }
    }
}

/// Generate a privacy-preserving pseudo device identifier (`TS` + 16 uppercase hex chars).
pub fn generate_device_id() -> String {
    let seed = Uuid::new_v4().to_string();
    let digest = Md5::digest(seed.as_bytes());
    let hex_str = hex::encode_upper(digest);
    format!("TS{}", &hex_str[..16])
}
