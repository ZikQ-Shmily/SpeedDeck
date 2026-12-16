use crate::config::{SpeedTestConfig, TestMode};
use crate::error::{Result, SpeedDeckError};
use crate::latency::{measure_node_latency, LatencyResult};
use crate::nodes::{is_allowed_public_ip, Node};
use crate::units::bytes_to_mbps;
use chrono::{DateTime, Utc};
use md5::{Digest, Md5};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const PROTOCOL_MODEL: &str = "Android";
const PROTOCOL_APP: &str = "globalspeed";
const PROTOCOL_PKG: &str = "com.cnspeedtest.globalspeed";
const PROTOCOL_SALT: &str = "12345555";
const BOUNDARY: &str = "00content0boundary00";
const UA_DOWNLOAD: &str = "Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/100.0.4896.60 Safari/537.36";
const UA_UPLOAD: &str = "Dalvik/1.6.0 (Linux; U; Android 4.2.2; GT-I9505 Build/JDQ39)";
const UPLOAD_DECLARED_LEN: u64 = 900_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeedPhase {
    Preparing,
    Latency,
    Download,
    Upload,
    Completed,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeedSample {
    pub phase: SpeedPhase,
    /// Seconds elapsed since start of the current transfer phase.
    pub elapsed_secs: f64,
    /// Instantaneous 1-second sliding window speed in Mbps.
    pub instant_mbps: f64,
    /// Running post-warmup average speed in Mbps.
    pub avg_mbps: f64,
    /// Total cumulative bytes transferred in this phase.
    pub bytes: u64,
    /// Whether this sample was taken during the warm-up period.
    pub is_warmup: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeedTestProgress {
    pub task_id: String,
    pub node: Node,
    pub phase: SpeedPhase,
    /// Overall test progress percentage (0.0..=100.0).
    pub progress_pct: f64,
    pub current_mbps: f64,
    pub download_avg_mbps: f64,
    pub download_peak_mbps: f64,
    pub upload_avg_mbps: f64,
    pub upload_peak_mbps: f64,
    pub latency: Option<LatencyResult>,
    pub sample: Option<SpeedSample>,
    pub bytes_downloaded: u64,
    pub bytes_uploaded: u64,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeedTestResult {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub node: Node,
    pub mode: TestMode,
    pub download_avg_mbps: f64,
    pub download_peak_mbps: f64,
    pub upload_avg_mbps: f64,
    pub upload_peak_mbps: f64,
    pub latency: LatencyResult,
    pub duration_secs: f64,
    pub bytes_downloaded: u64,
    pub bytes_uploaded: u64,
    pub total_bytes: u64,
    pub samples: Vec<SpeedSample>,
    pub executor_label: String,
    pub status: String,
}

/// Sliding-window throughput estimator using real monotonic timestamps.
///
/// Design notes:
/// - Uses actual elapsed monotonic intervals rather than fixed-tick assumptions.
/// - Tracks monotonic cumulative byte counters across all worker threads.
/// - Computes exact trailing window throughput over the configured duration.
#[derive(Debug, Clone)]
pub struct SlidingWindowRate {
    window: Duration,
    points: VecDeque<(Instant, u64)>,
}

impl SlidingWindowRate {
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            points: VecDeque::with_capacity(16),
        }
    }

    pub fn record(&mut self, now: Instant, cumulative_bytes: u64) -> f64 {
        self.points.push_back((now, cumulative_bytes));

        // Trim entries strictly older than `window`, always keeping at least one anchor point
        // just before or at the window boundary so the span stays close to `window`.
        while self.points.len() > 2 {
            if let Some(&(second_ts, _)) = self.points.get(1) {
                if now.saturating_duration_since(second_ts) >= self.window {
                    self.points.pop_front();
                    continue;
                }
            }
            break;
        }

        if let Some(&(oldest_ts, oldest_bytes)) = self.points.front() {
            let dt = now.saturating_duration_since(oldest_ts).as_secs_f64();
            let delta = cumulative_bytes.saturating_sub(oldest_bytes);
            if dt >= 0.05 {
                return bytes_to_mbps(delta, dt);
            }
        }
        0.0
    }
}

fn md5_hex(input: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

/// Compute protocol handshake token required by speedtest server `/speed/dovalid`.
pub fn compute_session_token(device_id: &str, unix_secs: u64, bandwidth_hint: u32) -> String {
    let h1 = md5_hex(&format!("model={PROTOCOL_MODEL}&imei={device_id}"));
    let h2 = md5_hex(&format!(
        "stime={unix_secs}&band={bandwidth_hint}&rand={PROTOCOL_SALT}"
    ));
    md5_hex(&format!("{h1}{h2}"))
}

fn host_header(ip: &str, port: u16) -> String {
    if ip.contains(':') {
        format!("[{ip}]:{port}")
    } else {
        format!("{ip}:{port}")
    }
}

fn unix_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn decode_chunked_body(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::new();
    let mut pos = 0usize;
    while pos < bytes.len() {
        let Some(rel_end) = raw[pos..].find("\r\n") else {
            break;
        };
        let line_end = pos + rel_end;
        let len_hex = raw[pos..line_end].split(';').next().unwrap_or("").trim();
        let Ok(chunk_len) = usize::from_str_radix(len_hex, 16) else {
            break;
        };
        if chunk_len == 0 {
            break;
        }
        let data_start = line_end + 2;
        let data_end = (data_start + chunk_len).min(bytes.len());
        out.push_str(&String::from_utf8_lossy(&bytes[data_start..data_end]));
        pos = (data_end + 2).min(bytes.len());
    }
    out
}

pub async fn open_session(
    addr: SocketAddr,
    ip: &str,
    port: u16,
    device_id: &str,
    bandwidth_hint: u32,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Result<String> {
    let ts = unix_timestamp();
    let token = compute_session_token(device_id, ts, bandwidth_hint);

    // Attempt standard signed token first; some nodes accept empty token fallback.
    let first = send_dovalid(
        addr,
        ip,
        port,
        device_id,
        bandwidth_hint,
        ts,
        &token,
        timeout,
        cancel,
    )
    .await;
    match first {
        Ok(uuid) => Ok(uuid),
        Err(SpeedDeckError::Cancelled) => Err(SpeedDeckError::Cancelled),
        Err(first_err) => {
            if let Ok(uuid) = send_dovalid(
                addr,
                ip,
                port,
                device_id,
                bandwidth_hint,
                ts,
                "",
                timeout,
                cancel,
            )
            .await
            {
                Ok(uuid)
            } else {
                Err(first_err)
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn send_dovalid(
    addr: SocketAddr,
    ip: &str,
    port: u16,
    device_id: &str,
    bandwidth_hint: u32,
    ts: u64,
    token: &str,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Result<String> {
    let path = format!(
        "/speed/dovalid?key=&flag=true&bandwidth={bandwidth_hint}&model={PROTOCOL_MODEL}&imei={device_id}&time={ts}&app={PROTOCOL_APP}&token={token}&pkg={PROTOCOL_PKG}"
    );
    let req = format!(
        "GET {path} HTTP/1.1\r\nAccept: */*\r\nConnection: close\r\nUser-Agent: {UA_DOWNLOAD}\r\nHost: {}\r\n\r\n",
        host_header(ip, port)
    );

    let fut = async {
        let mut stream = TcpStream::connect(addr)
            .await
            .map_err(|e| SpeedDeckError::Session(format!("连接节点失败: {e}")))?;
        let _ = stream.set_nodelay(true);
        stream
            .write_all(req.as_bytes())
            .await
            .map_err(|e| SpeedDeckError::Session(format!("发送会话请求失败: {e}")))?;

        let mut buf = Vec::with_capacity(2048);
        let mut tmp = [0u8; 2048];
        loop {
            match stream.read(&mut tmp).await {
                Ok(0) => break,
                Ok(n) => {
                    buf.extend_from_slice(&tmp[..n]);
                    if buf.len() > 32_768 {
                        break;
                    }
                }
                Err(e) => {
                    if !buf.is_empty() {
                        break;
                    }
                    return Err(SpeedDeckError::Session(format!("读取会话响应失败: {e}")));
                }
            }
        }
        Ok::<Vec<u8>, SpeedDeckError>(buf)
    };

    let raw = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(SpeedDeckError::Cancelled),
        res = tokio::time::timeout(timeout, fut) => {
            match res {
                Ok(Ok(data)) => data,
                Ok(Err(e)) => return Err(e),
                Err(_) => return Err(SpeedDeckError::Session("会话初始化超时".into())),
            }
        }
    };

    let text = String::from_utf8_lossy(&raw);
    let (head, body) = match text.find("\r\n\r\n") {
        Some(pos) => (&text[..pos], &text[pos + 4..]),
        None => ("", text.as_ref()),
    };

    let decoded = if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        decode_chunked_body(body)
    } else {
        body.to_string()
    };

    let trimmed = decoded.trim();
    if let Some(uuid) = trimmed.strip_prefix("1-") {
        if !uuid.is_empty() {
            return Ok(uuid.to_string());
        }
    }
    if trimmed.starts_with("-1") {
        return Err(SpeedDeckError::Session(
            "节点繁忙、排队超限或服务暂不可用 (dovalid: -1)".into(),
        ));
    }
    if trimmed.starts_with('0') {
        return Err(SpeedDeckError::Session(
            "节点拒绝会话鉴权 (dovalid: 0)".into(),
        ));
    }
    if trimmed.starts_with('2') {
        return Err(SpeedDeckError::Session(
            "节点当前队列繁忙，请稍后重试 (dovalid: 2)".into(),
        ));
    }
    Err(SpeedDeckError::Session(format!(
        "会话返回异常响应: {}",
        trimmed.chars().take(120).collect::<String>()
    )))
}

pub async fn close_session(addr: SocketAddr, ip: &str, port: u16, session_key: &str) {
    let req = format!(
        "POST /speed/dovalid?key={session_key} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
        host_header(ip, port)
    );
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        if let Ok(mut stream) = TcpStream::connect(addr).await {
            let _ = stream.set_nodelay(true);
            let _ = stream.write_all(req.as_bytes()).await;
            let _ = stream.shutdown().await;
            let mut ack = [0u8; 64];
            let _ = stream.read(&mut ack).await;
        }
    })
    .await;
}

struct PhaseOutcome {
    avg_mbps: f64,
    peak_mbps: f64,
    total_bytes: u64,
    samples: Vec<SpeedSample>,
    traffic_limit_hit: bool,
}

/// Open a raw upstream download TCP stream to a validated node and return
/// `(stream, initial_payload_bytes_after_http_header)` for zero-buffer streaming relay.
pub async fn open_download_stream(
    addr: SocketAddr,
    ip: &str,
    port: u16,
    session_key: &str,
    worker_idx: usize,
    timeout: Duration,
) -> Result<(TcpStream, Vec<u8>)> {
    let ts = unix_timestamp();
    let host_hdr = host_header(ip, port);
    let req = format!(
        "GET /speed/File(1G).dl?r={ts}_{worker_idx}&key={session_key} HTTP/1.1\r\nAccept: */*\r\nConnection: close\r\nUser-Agent: {UA_DOWNLOAD}\r\nHost: {host_hdr}\r\n\r\n"
    );

    let mut stream = tokio::time::timeout(timeout, TcpStream::connect(addr))
        .await
        .map_err(|_| SpeedDeckError::Network("下载连接超时".into()))?
        .map_err(|e| SpeedDeckError::Network(format!("下载连接失败: {e}")))?;
    let _ = stream.set_nodelay(true);

    tokio::time::timeout(timeout, stream.write_all(req.as_bytes()))
        .await
        .map_err(|_| SpeedDeckError::Network("发送下载请求超时".into()))?
        .map_err(|e| SpeedDeckError::Network(format!("发送下载请求失败: {e}")))?;

    let mut hdr_buf = Vec::with_capacity(1024);
    let mut tmp = [0u8; 4096];
    loop {
        let n = tokio::time::timeout(timeout, stream.read(&mut tmp))
            .await
            .map_err(|_| SpeedDeckError::Network("读取下载响应头超时".into()))?
            .map_err(|e| SpeedDeckError::Network(format!("读取下载响应头失败: {e}")))?;
        if n == 0 {
            return Err(SpeedDeckError::Network("节点关闭连接（空响应）".into()));
        }
        hdr_buf.extend_from_slice(&tmp[..n]);
        if let Some(body_offset) = find_header_end(&hdr_buf) {
            let head = String::from_utf8_lossy(&hdr_buf[..body_offset]);
            if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
                let first_line = head.lines().next().unwrap_or("未知状态");
                return Err(SpeedDeckError::Network(format!(
                    "节点下载返回非 200 状态: {first_line}"
                )));
            }
            let initial = hdr_buf[body_offset..].to_vec();
            return Ok((stream, initial));
        }
        if hdr_buf.len() > 16_384 {
            return Err(SpeedDeckError::Network("响应头异常过长".into()));
        }
    }
}

/// Open a raw upstream upload TCP stream to a validated node and send the protocol multipart header.
pub async fn open_upload_stream(
    addr: SocketAddr,
    ip: &str,
    port: u16,
    session_key: &str,
    worker_idx: usize,
    timeout: Duration,
) -> Result<TcpStream> {
    let host_hdr = host_header(ip, port);
    let now_str = Utc::now().format("%Y%m%d_%H%M%S_%3f");
    let fname = format!("SPEED_{now_str}_{worker_idx}");
    let multipart_prefix = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"upload\";filename=\"{fname}\"\r\n\r\n"
    );
    let header = format!(
        "POST /speed/doAnalsLoad.do HTTP/1.1\r\nConnection: close\r\nCache-Control: no-cache\r\nCharset: UTF-8\r\nKey: {session_key}\r\nContent-Type: multipart/form-data;boundary={BOUNDARY}\r\nUser-Agent: {UA_UPLOAD}\r\nHost: {host_hdr}\r\nAccept-Encoding: gzip\r\nContent-Length: {UPLOAD_DECLARED_LEN}\r\n\r\n{multipart_prefix}"
    );

    let mut stream = tokio::time::timeout(timeout, TcpStream::connect(addr))
        .await
        .map_err(|_| SpeedDeckError::Network("上传连接超时".into()))?
        .map_err(|e| SpeedDeckError::Network(format!("上传连接失败: {e}")))?;
    let _ = stream.set_nodelay(true);

    tokio::time::timeout(timeout, stream.write_all(header.as_bytes()))
        .await
        .map_err(|_| SpeedDeckError::Network("发送上传请求头超时".into()))?
        .map_err(|e| SpeedDeckError::Network(format!("发送上传请求头失败: {e}")))?;

    Ok(stream)
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|pos| pos + 4)
}

#[allow(clippy::too_many_arguments)]
async fn run_download_phase<F>(
    addr: SocketAddr,
    ip: &str,
    port: u16,
    session_key: &str,
    config: &SpeedTestConfig,
    cancel: &CancellationToken,
    prior_bytes: u64,
    on_sample: F,
) -> Result<PhaseOutcome>
where
    F: Fn(SpeedSample, f64, f64, u64) + Send + Sync,
{
    let total_bytes = Arc::new(AtomicU64::new(0));
    let failed_workers = Arc::new(AtomicUsize::new(0));
    let phase_stop = cancel.child_token();
    let threads = config.download_threads.clamp(1, 32);
    let connect_timeout = Duration::from_secs(config.connect_timeout_secs.clamp(1, 30));
    let host_hdr = host_header(ip, port);

    let mut handles = Vec::with_capacity(threads);
    for worker_idx in 0..threads {
        let stop = phase_stop.clone();
        let counter = total_bytes.clone();
        let failed = failed_workers.clone();
        let key = session_key.to_string();
        let host_hdr = host_hdr.clone();

        handles.push(tokio::spawn(async move {
            let mut connected_once = false;
            let mut read_buf = vec![0u8; 65_536];

            while !stop.is_cancelled() {
                let ts = unix_timestamp();
                let req = format!(
                    "GET /speed/File(1G).dl?r={ts}_{worker_idx}&key={key} HTTP/1.1\r\nAccept: */*\r\nConnection: close\r\nUser-Agent: {UA_DOWNLOAD}\r\nHost: {host_hdr}\r\n\r\n"
                );

                let conn = tokio::select! {
                    biased;
                    _ = stop.cancelled() => break,
                    r = tokio::time::timeout(connect_timeout, TcpStream::connect(addr)) => r,
                };

                let mut stream = match conn {
                    Ok(Ok(s)) => s,
                    _ => {
                        if !connected_once {
                            failed.fetch_add(1, Ordering::Relaxed);
                        }
                        break;
                    }
                };
                let _ = stream.set_nodelay(true);

                let write_res = tokio::select! {
                    biased;
                    _ = stop.cancelled() => break,
                    r = tokio::time::timeout(connect_timeout, stream.write_all(req.as_bytes())) => r,
                };
                if !matches!(write_res, Ok(Ok(()))) {
                    if !connected_once {
                        failed.fetch_add(1, Ordering::Relaxed);
                    }
                    break;
                }

                // Read HTTP response header before counting payload bytes
                let mut hdr_buf = Vec::with_capacity(1024);
                let mut header_ok = false;
                while !stop.is_cancelled() {
                    let read_res = tokio::select! {
                        biased;
                        _ = stop.cancelled() => break,
                        r = tokio::time::timeout(connect_timeout, stream.read(&mut read_buf[..4096])) => r,
                    };
                    match read_res {
                        Ok(Ok(0)) | Ok(Err(_)) | Err(_) => break,
                        Ok(Ok(n)) => {
                            hdr_buf.extend_from_slice(&read_buf[..n]);
                            if let Some(body_offset) = find_header_end(&hdr_buf) {
                                let status_line = String::from_utf8_lossy(&hdr_buf[..body_offset]);
                                if status_line.starts_with("HTTP/1.1 200")
                                    || status_line.starts_with("HTTP/1.0 200")
                                {
                                    header_ok = true;
                                    connected_once = true;
                                    let initial_payload = hdr_buf.len().saturating_sub(body_offset);
                                    if initial_payload > 0 {
                                        counter.fetch_add(initial_payload as u64, Ordering::Relaxed);
                                    }
                                }
                                break;
                            }
                            if hdr_buf.len() > 16_384 {
                                break;
                            }
                        }
                    }
                }

                if !header_ok {
                    if !connected_once {
                        failed.fetch_add(1, Ordering::Relaxed);
                    }
                    break;
                }

                // Stream payload bytes until EOF or stop signal
                while !stop.is_cancelled() {
                    let read_res = tokio::select! {
                        biased;
                        _ = stop.cancelled() => break,
                        r = tokio::time::timeout(Duration::from_secs(4), stream.read(&mut read_buf)) => r,
                    };
                    match read_res {
                        Ok(Ok(0)) => break, // File finished, outer loop reconnects if time remains
                        Ok(Ok(n)) => {
                            counter.fetch_add(n as u64, Ordering::Relaxed);
                        }
                        Ok(Err(_)) | Err(_) => break,
                    }
                }
            }
        }));
    }

    let outcome = sample_transfer_phase(
        SpeedPhase::Download,
        config,
        &total_bytes,
        &failed_workers,
        threads,
        cancel,
        &phase_stop,
        prior_bytes,
        on_sample,
    )
    .await;

    phase_stop.cancel();
    for h in handles {
        let _ = tokio::time::timeout(Duration::from_secs(2), h).await;
    }

    outcome
}

#[allow(clippy::too_many_arguments)]
async fn run_upload_phase<F>(
    addr: SocketAddr,
    ip: &str,
    port: u16,
    session_key: &str,
    config: &SpeedTestConfig,
    cancel: &CancellationToken,
    prior_bytes: u64,
    on_sample: F,
) -> Result<PhaseOutcome>
where
    F: Fn(SpeedSample, f64, f64, u64) + Send + Sync,
{
    let total_bytes = Arc::new(AtomicU64::new(0));
    let failed_workers = Arc::new(AtomicUsize::new(0));
    let phase_stop = cancel.child_token();
    let threads = config.upload_threads.clamp(1, 32);
    let connect_timeout = Duration::from_secs(config.connect_timeout_secs.clamp(1, 30));
    let host_hdr = host_header(ip, port);

    // Pre-generate incompressible pseudo-random payload buffer shared across upload workers
    let mut chunk = vec![0u8; 65_536];
    rand::thread_rng().fill_bytes(&mut chunk);
    let chunk = Arc::new(chunk);

    let mut handles = Vec::with_capacity(threads);
    for worker_idx in 0..threads {
        let stop = phase_stop.clone();
        let counter = total_bytes.clone();
        let failed = failed_workers.clone();
        let key = session_key.to_string();
        let host_hdr = host_hdr.clone();
        let chunk = chunk.clone();

        handles.push(tokio::spawn(async move {
            let mut connected_once = false;

            while !stop.is_cancelled() {
                let now_str = Utc::now().format("%Y%m%d_%H%M%S_%3f");
                let fname = format!("SPEED_{now_str}_{worker_idx}");
                let multipart_prefix = format!(
                    "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"upload\";filename=\"{fname}\"\r\n\r\n"
                );
                let header = format!(
                    "POST /speed/doAnalsLoad.do HTTP/1.1\r\nConnection: close\r\nCache-Control: no-cache\r\nCharset: UTF-8\r\nKey: {key}\r\nContent-Type: multipart/form-data;boundary={BOUNDARY}\r\nUser-Agent: {UA_UPLOAD}\r\nHost: {host_hdr}\r\nAccept-Encoding: gzip\r\nContent-Length: {UPLOAD_DECLARED_LEN}\r\n\r\n{multipart_prefix}"
                );

                let conn = tokio::select! {
                    biased;
                    _ = stop.cancelled() => break,
                    r = tokio::time::timeout(connect_timeout, TcpStream::connect(addr)) => r,
                };
                let mut stream = match conn {
                    Ok(Ok(s)) => s,
                    _ => {
                        if !connected_once {
                            failed.fetch_add(1, Ordering::Relaxed);
                        }
                        break;
                    }
                };
                let _ = stream.set_nodelay(true);

                let hdr_res = tokio::select! {
                    biased;
                    _ = stop.cancelled() => break,
                    r = tokio::time::timeout(connect_timeout, stream.write_all(header.as_bytes())) => r,
                };
                if !matches!(hdr_res, Ok(Ok(()))) {
                    if !connected_once {
                        failed.fetch_add(1, Ordering::Relaxed);
                    }
                    break;
                }
                connected_once = true;

                let max_body = UPLOAD_DECLARED_LEN.saturating_sub(multipart_prefix.len() as u64 + 128);
                let mut sent_this_conn = 0u64;

                while !stop.is_cancelled() && sent_this_conn < max_body {
                    let remaining = (max_body - sent_this_conn) as usize;
                    let slice = &chunk[..chunk.len().min(remaining)];
                    let wr = tokio::select! {
                        biased;
                        _ = stop.cancelled() => break,
                        r = tokio::time::timeout(Duration::from_secs(4), stream.write(slice)) => r,
                    };
                    match wr {
                        Ok(Ok(0)) | Ok(Err(_)) | Err(_) => break,
                        Ok(Ok(n)) => {
                            sent_this_conn += n as u64;
                            counter.fetch_add(n as u64, Ordering::Relaxed);
                        }
                    }
                }
                let _ = stream.shutdown().await;
            }
        }));
    }

    let outcome = sample_transfer_phase(
        SpeedPhase::Upload,
        config,
        &total_bytes,
        &failed_workers,
        threads,
        cancel,
        &phase_stop,
        prior_bytes,
        on_sample,
    )
    .await;

    phase_stop.cancel();
    for h in handles {
        let _ = tokio::time::timeout(Duration::from_secs(2), h).await;
    }

    outcome
}

#[allow(clippy::too_many_arguments)]
async fn sample_transfer_phase<F>(
    phase: SpeedPhase,
    config: &SpeedTestConfig,
    total_bytes: &Arc<AtomicU64>,
    failed_workers: &Arc<AtomicUsize>,
    threads: usize,
    cancel: &CancellationToken,
    phase_stop: &CancellationToken,
    prior_bytes: u64,
    on_sample: F,
) -> Result<PhaseOutcome>
where
    F: Fn(SpeedSample, f64, f64, u64) + Send + Sync,
{
    let warmup_dur = Duration::from_secs(config.warmup_secs);
    let measure_dur = Duration::from_secs(config.duration_secs.max(1));
    let total_dur = warmup_dur + measure_dur;
    let tick_dur = Duration::from_millis(250);
    let max_traffic_bytes = config
        .max_traffic_mb
        .map(|mb| mb.saturating_mul(1024 * 1024));

    let phase_start = Instant::now();
    let mut slider = SlidingWindowRate::new(Duration::from_secs(1));
    slider.record(phase_start, 0);

    let mut warmup_anchor: Option<(Instant, u64)> = if warmup_dur.is_zero() {
        Some((phase_start, 0))
    } else {
        None
    };

    let mut peak_mbps = 0.0_f64;
    let mut samples = Vec::with_capacity((total_dur.as_secs() as usize) * 4 + 4);
    let mut traffic_limit_hit = false;

    loop {
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(phase_start);
        if elapsed >= total_dur {
            break;
        }
        let sleep_for = tick_dur.min(total_dur.saturating_sub(elapsed));

        tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(SpeedDeckError::Cancelled),
            _ = tokio::time::sleep(sleep_for) => {}
        }

        let tick_now = Instant::now();
        let cur_bytes = total_bytes.load(Ordering::Relaxed);
        let tick_elapsed = tick_now.saturating_duration_since(phase_start);
        let instant_mbps = slider.record(tick_now, cur_bytes);

        let is_warmup = tick_elapsed < warmup_dur;
        if !is_warmup && warmup_anchor.is_none() {
            warmup_anchor = Some((tick_now, cur_bytes));
        }

        let running_avg = if let Some((anchor_ts, anchor_bytes)) = warmup_anchor {
            let m_dt = tick_now.saturating_duration_since(anchor_ts).as_secs_f64();
            if m_dt >= 0.05 {
                bytes_to_mbps(cur_bytes.saturating_sub(anchor_bytes), m_dt)
            } else {
                instant_mbps
            }
        } else {
            bytes_to_mbps(cur_bytes, tick_elapsed.as_secs_f64())
        };

        if !is_warmup && instant_mbps > peak_mbps {
            peak_mbps = instant_mbps;
        }

        let sample = SpeedSample {
            phase,
            elapsed_secs: (tick_elapsed.as_secs_f64() * 100.0).round() / 100.0,
            instant_mbps: (instant_mbps * 100.0).round() / 100.0,
            avg_mbps: (running_avg * 100.0).round() / 100.0,
            bytes: cur_bytes,
            is_warmup,
        };
        samples.push(sample.clone());
        on_sample(sample, running_avg, peak_mbps, cur_bytes);

        if failed_workers.load(Ordering::Relaxed) >= threads && cur_bytes == 0 {
            phase_stop.cancel();
            return Err(SpeedDeckError::Network(format!(
                "{}连接全部失败，无法传输数据",
                if phase == SpeedPhase::Download {
                    "下载"
                } else {
                    "上传"
                }
            )));
        }

        if let Some(limit) = max_traffic_bytes {
            if prior_bytes.saturating_add(cur_bytes) >= limit {
                traffic_limit_hit = true;
                break;
            }
        }
    }

    // Snapshot final counters BEFORE cancelling workers so teardown never attenuates throughput.
    let end_now = Instant::now();
    let final_bytes = total_bytes.load(Ordering::Relaxed);
    let (avg_mbps, effective_peak) = match warmup_anchor {
        Some((anchor_ts, anchor_bytes)) => {
            let m_dt = end_now.saturating_duration_since(anchor_ts).as_secs_f64();
            let avg = bytes_to_mbps(final_bytes.saturating_sub(anchor_bytes), m_dt);
            (avg, peak_mbps.max(avg))
        }
        None => {
            let total_dt = end_now.saturating_duration_since(phase_start).as_secs_f64();
            let avg = bytes_to_mbps(final_bytes, total_dt);
            (avg, peak_mbps.max(avg))
        }
    };

    Ok(PhaseOutcome {
        avg_mbps: (avg_mbps * 100.0).round() / 100.0,
        peak_mbps: (effective_peak * 100.0).round() / 100.0,
        total_bytes: final_bytes,
        samples,
        traffic_limit_hit,
    })
}

/// Run a complete single-node speed test (Latency -> Download -> Upload) with real-time progress events.
#[allow(clippy::too_many_arguments)]
pub async fn run_speedtest<F>(
    task_id: String,
    node: Node,
    config: SpeedTestConfig,
    device_id: String,
    executor_label: String,
    cancel: CancellationToken,
    allow_local: bool,
    on_progress: F,
) -> Result<SpeedTestResult>
where
    F: Fn(SpeedTestProgress) + Send + Sync + 'static,
{
    config.validate()?;

    let parsed_ip: IpAddr = node
        .ip
        .parse()
        .map_err(|_| SpeedDeckError::InvalidConfig(format!("无效节点 IP: {}", node.ip)))?;
    if !allow_local && !is_allowed_public_ip(parsed_ip) {
        return Err(SpeedDeckError::ForbiddenTarget(node.ip.clone()));
    }
    let addr = SocketAddr::new(parsed_ip, node.port);
    let started = Instant::now();
    let on_progress = Arc::new(on_progress);

    on_progress(SpeedTestProgress {
        task_id: task_id.clone(),
        node: node.clone(),
        phase: SpeedPhase::Preparing,
        progress_pct: 2.0,
        current_mbps: 0.0,
        download_avg_mbps: 0.0,
        download_peak_mbps: 0.0,
        upload_avg_mbps: 0.0,
        upload_peak_mbps: 0.0,
        latency: None,
        sample: None,
        bytes_downloaded: 0,
        bytes_uploaded: 0,
        message: Some(format!("正在准备连接节点 {}...", node.name)),
    });

    // Phase 1: Latency & Jitter
    on_progress(SpeedTestProgress {
        task_id: task_id.clone(),
        node: node.clone(),
        phase: SpeedPhase::Latency,
        progress_pct: 8.0,
        current_mbps: 0.0,
        download_avg_mbps: 0.0,
        download_peak_mbps: 0.0,
        upload_avg_mbps: 0.0,
        upload_peak_mbps: 0.0,
        latency: None,
        sample: None,
        bytes_downloaded: 0,
        bytes_uploaded: 0,
        message: Some(format!(
            "正在测量 TCP 延迟与抖动 ({} 次)...",
            config.latency_count
        )),
    });

    let latency = measure_node_latency(
        &node.ip,
        node.port,
        config.latency_count,
        Duration::from_secs(config.connect_timeout_secs.min(5)),
        &cancel,
        allow_local,
    )
    .await?;

    if latency.succeeded == 0 {
        return Err(SpeedDeckError::Network(format!(
            "节点 {} ({}:{}) TCP 连通性探测全部失败",
            node.name, node.ip, node.port
        )));
    }

    // Open speedtest session
    let session_key = open_session(
        addr,
        &node.ip,
        node.port,
        &device_id,
        config.bandwidth_hint_mbps,
        Duration::from_secs(config.connect_timeout_secs),
        &cancel,
    )
    .await?;

    let mut download_avg = 0.0_f64;
    let mut download_peak = 0.0_f64;
    let mut upload_avg = 0.0_f64;
    let mut upload_peak = 0.0_f64;
    let mut bytes_downloaded = 0u64;
    let mut bytes_uploaded = 0u64;
    let mut all_samples = Vec::new();
    let total_phase_secs = (config.warmup_secs + config.duration_secs).max(1) as f64;

    let run_dl = matches!(config.mode, TestMode::Full | TestMode::DownloadOnly);
    let run_ul = matches!(config.mode, TestMode::Full | TestMode::UploadOnly);

    let test_res: Result<()> = async {
        if run_dl {
            let dl_start_pct = 15.0;
            let dl_span_pct = if run_ul { 42.5 } else { 82.0 };
            let task_id_c = task_id.clone();
            let node_c = node.clone();
            let lat_c = latency.clone();
            let cb = on_progress.clone();

            let dl_outcome = run_download_phase(
                addr,
                &node.ip,
                node.port,
                &session_key,
                &config,
                &cancel,
                0,
                move |sample, avg, peak, bytes| {
                    let frac = (sample.elapsed_secs / total_phase_secs).clamp(0.0, 1.0);
                    cb(SpeedTestProgress {
                        task_id: task_id_c.clone(),
                        node: node_c.clone(),
                        phase: SpeedPhase::Download,
                        progress_pct: dl_start_pct + frac * dl_span_pct,
                        current_mbps: sample.instant_mbps,
                        download_avg_mbps: (avg * 100.0).round() / 100.0,
                        download_peak_mbps: (peak * 100.0).round() / 100.0,
                        upload_avg_mbps: 0.0,
                        upload_peak_mbps: 0.0,
                        latency: Some(lat_c.clone()),
                        sample: Some(sample),
                        bytes_downloaded: bytes,
                        bytes_uploaded: 0,
                        message: None,
                    });
                },
            )
            .await?;

            download_avg = dl_outcome.avg_mbps;
            download_peak = dl_outcome.peak_mbps;
            bytes_downloaded = dl_outcome.total_bytes;
            all_samples.extend(dl_outcome.samples);

            if dl_outcome.traffic_limit_hit {
                return Err(SpeedDeckError::TrafficLimitReached(
                    config.max_traffic_mb.unwrap_or(0),
                ));
            }
        }

        if run_ul {
            let ul_start_pct = if run_dl { 57.5 } else { 15.0 };
            let ul_span_pct = if run_dl { 40.5 } else { 82.0 };
            let task_id_c = task_id.clone();
            let node_c = node.clone();
            let lat_c = latency.clone();
            let cb = on_progress.clone();
            let dl_avg_snap = download_avg;
            let dl_peak_snap = download_peak;
            let dl_bytes_snap = bytes_downloaded;

            let ul_outcome = run_upload_phase(
                addr,
                &node.ip,
                node.port,
                &session_key,
                &config,
                &cancel,
                bytes_downloaded,
                move |sample, avg, peak, bytes| {
                    let frac = (sample.elapsed_secs / total_phase_secs).clamp(0.0, 1.0);
                    cb(SpeedTestProgress {
                        task_id: task_id_c.clone(),
                        node: node_c.clone(),
                        phase: SpeedPhase::Upload,
                        progress_pct: ul_start_pct + frac * ul_span_pct,
                        current_mbps: sample.instant_mbps,
                        download_avg_mbps: dl_avg_snap,
                        download_peak_mbps: dl_peak_snap,
                        upload_avg_mbps: (avg * 100.0).round() / 100.0,
                        upload_peak_mbps: (peak * 100.0).round() / 100.0,
                        latency: Some(lat_c.clone()),
                        sample: Some(sample),
                        bytes_downloaded: dl_bytes_snap,
                        bytes_uploaded: bytes,
                        message: None,
                    });
                },
            )
            .await?;

            upload_avg = ul_outcome.avg_mbps;
            upload_peak = ul_outcome.peak_mbps;
            bytes_uploaded = ul_outcome.total_bytes;
            all_samples.extend(ul_outcome.samples);

            if ul_outcome.traffic_limit_hit {
                return Err(SpeedDeckError::TrafficLimitReached(
                    config.max_traffic_mb.unwrap_or(0),
                ));
            }
        }

        Ok(())
    }
    .await;

    // Always close session cleanly regardless of outcome or cancellation
    close_session(addr, &node.ip, node.port, &session_key).await;

    match test_res {
        Ok(()) => {}
        Err(SpeedDeckError::Cancelled) => {
            on_progress(SpeedTestProgress {
                task_id: task_id.clone(),
                node: node.clone(),
                phase: SpeedPhase::Cancelled,
                progress_pct: 100.0,
                current_mbps: 0.0,
                download_avg_mbps: download_avg,
                download_peak_mbps: download_peak,
                upload_avg_mbps: upload_avg,
                upload_peak_mbps: upload_peak,
                latency: Some(latency),
                sample: None,
                bytes_downloaded,
                bytes_uploaded,
                message: Some("测速任务已取消".into()),
            });
            return Err(SpeedDeckError::Cancelled);
        }
        Err(err) => {
            on_progress(SpeedTestProgress {
                task_id: task_id.clone(),
                node: node.clone(),
                phase: SpeedPhase::Failed,
                progress_pct: 100.0,
                current_mbps: 0.0,
                download_avg_mbps: download_avg,
                download_peak_mbps: download_peak,
                upload_avg_mbps: upload_avg,
                upload_peak_mbps: upload_peak,
                latency: Some(latency),
                sample: None,
                bytes_downloaded,
                bytes_uploaded,
                message: Some(err.to_string()),
            });
            return Err(err);
        }
    }

    let duration_secs = (started.elapsed().as_secs_f64() * 100.0).round() / 100.0;
    let total_bytes = bytes_downloaded.saturating_add(bytes_uploaded);

    let result = SpeedTestResult {
        id: Uuid::new_v4().to_string(),
        created_at: Utc::now(),
        node: node.clone(),
        mode: config.mode,
        download_avg_mbps: download_avg,
        download_peak_mbps: download_peak,
        upload_avg_mbps: upload_avg,
        upload_peak_mbps: upload_peak,
        latency: latency.clone(),
        duration_secs,
        bytes_downloaded,
        bytes_uploaded,
        total_bytes,
        samples: all_samples,
        executor_label,
        status: "completed".to_string(),
    };

    on_progress(SpeedTestProgress {
        task_id,
        node,
        phase: SpeedPhase::Completed,
        progress_pct: 100.0,
        current_mbps: 0.0,
        download_avg_mbps: download_avg,
        download_peak_mbps: download_peak,
        upload_avg_mbps: upload_avg,
        upload_peak_mbps: upload_peak,
        latency: Some(latency),
        sample: None,
        bytes_downloaded,
        bytes_uploaded,
        message: Some("测速完成".into()),
    });

    Ok(result)
}
