use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SpeedUnit {
    #[default]
    Mbps,
    Gbps,
    #[serde(rename = "mbps_bytes", alias = "mb/s", alias = "mbs")]
    MBps,
    #[serde(rename = "gbps_bytes", alias = "gb/s", alias = "gbs")]
    GBps,
}

impl SpeedUnit {
    pub fn label(self) -> &'static str {
        match self {
            SpeedUnit::Mbps => "Mbps",
            SpeedUnit::Gbps => "Gbps",
            SpeedUnit::MBps => "MB/s",
            SpeedUnit::GBps => "GB/s",
        }
    }

    /// Convert a speed value in Mbps into the target display unit.
    pub fn from_mbps(self, mbps: f64) -> f64 {
        match self {
            SpeedUnit::Mbps => mbps,
            SpeedUnit::Gbps => mbps / 1000.0,
            SpeedUnit::MBps => mbps / 8.0,
            SpeedUnit::GBps => mbps / 8000.0,
        }
    }

    pub fn format_mbps(self, mbps: f64) -> String {
        let v = self.from_mbps(mbps);
        match self {
            SpeedUnit::Mbps => format!("{v:.2} Mbps"),
            SpeedUnit::Gbps => format!("{v:.3} Gbps"),
            SpeedUnit::MBps => format!("{v:.2} MB/s"),
            SpeedUnit::GBps => format!("{v:.4} GB/s"),
        }
    }
}

impl fmt::Display for SpeedUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

impl FromStr for SpeedUnit {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "mbps" => Ok(SpeedUnit::Mbps),
            "gbps" => Ok(SpeedUnit::Gbps),
            "mb/s" | "mbs" | "mbps_bytes" => Ok(SpeedUnit::MBps),
            "gb/s" | "gbs" | "gbps_bytes" => Ok(SpeedUnit::GBps),
            other => Err(format!(
                "不支持的速率单位: {other}（可选: mbps, gbps, mb/s, gb/s）"
            )),
        }
    }
}

/// Convert transferred bytes over an elapsed duration into Mbps (megabits per second, 1e6 bits/s).
pub fn bytes_to_mbps(bytes: u64, elapsed_secs: f64) -> f64 {
    if elapsed_secs <= 0.0 || !elapsed_secs.is_finite() {
        return 0.0;
    }
    (bytes as f64 * 8.0) / elapsed_secs / 1_000_000.0
}

/// Format byte count into human-readable decimal size (B, KB, MB, GB).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}
