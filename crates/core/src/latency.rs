use crate::error::{Result, SpeedDeckError};
use crate::nodes::is_allowed_public_ip;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LatencyProbeMethod {
    TcpConnect,
    IcmpPing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LatencyResult {
    pub avg_ms: Option<f64>,
    pub min_ms: Option<f64>,
    pub max_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub sent: u32,
    pub succeeded: u32,
    pub failed: u32,
    /// Explicit TCP handshake failure percentage (never mislabeled as ICMP packet loss).
    pub tcp_fail_rate_pct: f64,
    /// ICMP packet loss percentage — populated only when an actual ICMP probe ran.
    pub icmp_loss_pct: Option<f64>,
    pub probe_method: LatencyProbeMethod,
    pub samples_ms: Vec<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeFailure {
    Timeout,
    Refused,
    Unreachable,
    Cancelled,
    Forbidden,
    Other,
}

impl ProbeFailure {
    pub fn as_message(self) -> &'static str {
        match self {
            ProbeFailure::Timeout => "连接超时",
            ProbeFailure::Refused => "连接被拒绝",
            ProbeFailure::Unreachable => "网络或主机不可达",
            ProbeFailure::Cancelled => "已取消",
            ProbeFailure::Forbidden => "禁止访问非公网地址",
            ProbeFailure::Other => "连接失败",
        }
    }
}

/// Measure a single TCP connect handshake RTT in milliseconds.
pub async fn probe_tcp_once(
    ip: &str,
    port: u16,
    timeout: Duration,
    cancel: &CancellationToken,
    allow_local: bool,
) -> std::result::Result<f64, ProbeFailure> {
    if cancel.is_cancelled() {
        return Err(ProbeFailure::Cancelled);
    }

    let parsed: IpAddr = ip.parse().map_err(|_| ProbeFailure::Other)?;
    if !allow_local && !is_allowed_public_ip(parsed) {
        return Err(ProbeFailure::Forbidden);
    }
    let addr = SocketAddr::new(parsed, port);

    let started = Instant::now();
    let connect_fut = tokio::time::timeout(timeout, TcpStream::connect(addr));

    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(ProbeFailure::Cancelled),
        res = connect_fut => {
            match res {
                Ok(Ok(stream)) => {
                    let rtt_ms = started.elapsed().as_secs_f64() * 1000.0;
                    drop(stream);
                    Ok((rtt_ms * 100.0).round() / 100.0)
                }
                Ok(Err(err)) => {
                    use std::io::ErrorKind;
                    match err.kind() {
                        ErrorKind::ConnectionRefused => Err(ProbeFailure::Refused),
                        ErrorKind::TimedOut => Err(ProbeFailure::Timeout),
                        ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable => {
                            Err(ProbeFailure::Unreachable)
                        }
                        _ => Err(ProbeFailure::Other),
                    }
                }
                Err(_) => Err(ProbeFailure::Timeout),
            }
        }
    }
}

/// Compute latency summary statistics from successful RTT samples (ms).
/// Jitter is computed as mean absolute difference between consecutive RTT samples.
pub fn compute_latency_stats(samples_ms: &[f64], sent: u32) -> LatencyResult {
    let succeeded = samples_ms.len() as u32;
    let failed = sent.saturating_sub(succeeded);
    let tcp_fail_rate_pct = if sent > 0 {
        ((failed as f64 / sent as f64) * 10000.0).round() / 100.0
    } else {
        0.0
    };

    if samples_ms.is_empty() {
        return LatencyResult {
            avg_ms: None,
            min_ms: None,
            max_ms: None,
            jitter_ms: None,
            sent,
            succeeded,
            failed,
            tcp_fail_rate_pct,
            icmp_loss_pct: None,
            probe_method: LatencyProbeMethod::TcpConnect,
            samples_ms: Vec::new(),
        };
    }

    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    let mut sum = 0.0;
    for &s in samples_ms {
        if s < min_v {
            min_v = s;
        }
        if s > max_v {
            max_v = s;
        }
        sum += s;
    }
    let avg_v = sum / (samples_ms.len() as f64);

    let jitter_v = if samples_ms.len() >= 2 {
        let diff_sum: f64 = samples_ms.windows(2).map(|w| (w[1] - w[0]).abs()).sum();
        Some(((diff_sum / (samples_ms.len() - 1) as f64) * 100.0).round() / 100.0)
    } else {
        Some(0.0)
    };

    LatencyResult {
        avg_ms: Some((avg_v * 100.0).round() / 100.0),
        min_ms: Some((min_v * 100.0).round() / 100.0),
        max_ms: Some((max_v * 100.0).round() / 100.0),
        jitter_ms: jitter_v,
        sent,
        succeeded,
        failed,
        tcp_fail_rate_pct,
        icmp_loss_pct: None,
        probe_method: LatencyProbeMethod::TcpConnect,
        samples_ms: samples_ms.to_vec(),
    }
}

/// Run `count` sequential TCP handshake probes to measure RTT, jitter, and TCP connection failure rate.
pub async fn measure_node_latency(
    ip: &str,
    port: u16,
    count: u32,
    timeout: Duration,
    cancel: &CancellationToken,
    allow_local: bool,
) -> Result<LatencyResult> {
    let parsed: IpAddr = ip
        .parse()
        .map_err(|_| SpeedDeckError::InvalidConfig(format!("无效 IP 地址: {ip}")))?;
    if !allow_local && !is_allowed_public_ip(parsed) {
        return Err(SpeedDeckError::ForbiddenTarget(ip.to_string()));
    }

    let total_probes = count.clamp(1, 20);
    let mut samples = Vec::with_capacity(total_probes as usize);
    let mut sent = 0u32;

    for i in 0..total_probes {
        if cancel.is_cancelled() {
            return Err(SpeedDeckError::Cancelled);
        }
        sent += 1;
        match probe_tcp_once(ip, port, timeout, cancel, allow_local).await {
            Ok(rtt) => samples.push(rtt),
            Err(ProbeFailure::Cancelled) => return Err(SpeedDeckError::Cancelled),
            Err(ProbeFailure::Forbidden) => {
                return Err(SpeedDeckError::ForbiddenTarget(ip.to_string()))
            }
            Err(_) => {}
        }

        if i + 1 < total_probes {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(SpeedDeckError::Cancelled),
                _ = tokio::time::sleep(Duration::from_millis(80)) => {}
            }
        }
    }

    Ok(compute_latency_stats(&samples, sent))
}
