use speeddeck_core::{
    bytes_to_mbps, compute_latency_stats, run_speedtest, LatencyProbeMethod, Node,
    SlidingWindowRate, SpeedTestConfig, TestMode,
};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

#[test]
fn sliding_window_computes_exact_rate_without_halving() {
    let t0 = Instant::now();
    let mut sw = SlidingWindowRate::new(Duration::from_secs(1));
    sw.record(t0, 0);

    // Simulate exact 100 Mbps = 12,500,000 bytes/sec sampled every 250ms
    let bytes_per_tick: u64 = 3_125_000;
    let mut cumulative = 0u64;
    let mut last_rate = 0.0;
    for step in 1..=12 {
        cumulative += bytes_per_tick;
        let ts = t0 + Duration::from_millis(step * 250);
        last_rate = sw.record(ts, cumulative);
    }
    assert!(
        (last_rate - 100.0).abs() < 0.05,
        "expected ~100.0 Mbps, got {last_rate}"
    );
    assert!((bytes_to_mbps(12_500_000, 1.0) - 100.0).abs() < 0.001);
}

#[test]
fn latency_stats_never_masquerade_tcp_failures_as_icmp_loss() {
    let res = compute_latency_stats(&[10.0, 14.0, 12.0, 16.0], 5);
    assert_eq!(res.probe_method, LatencyProbeMethod::TcpConnect);
    assert_eq!(res.sent, 5);
    assert_eq!(res.succeeded, 4);
    assert_eq!(res.failed, 1);
    assert!((res.tcp_fail_rate_pct - 20.0).abs() < 0.01);
    assert!(res.icmp_loss_pct.is_none());
    assert!((res.avg_ms.unwrap() - 13.0).abs() < 0.01);
    assert!((res.min_ms.unwrap() - 10.0).abs() < 0.01);
    assert!((res.max_ms.unwrap() - 16.0).abs() < 0.01);
    // |14-10|=4, |12-14|=2, |16-12|=4 -> avg 3.33ms
    assert!((res.jitter_ms.unwrap() - 3.33).abs() < 0.02);
}

/// Start a controllable mock speedtest server speaking the exact protocol:
/// - GET /speed/dovalid -> 1-<uuid> (chunked)
/// - GET /speed/File(1G).dl -> streams rate-paced bytes
/// - POST /speed/doAnalsLoad.do -> drains rate-paced bytes
/// - POST /speed/dovalid -> records session close
async fn spawn_mock_speed_server(
    dl_bytes_per_sec_per_conn: u64,
    ul_bytes_per_sec_per_conn: u64,
) -> (
    u16,
    Arc<AtomicU64>,
    Arc<AtomicU64>,
    Arc<AtomicBool>,
    tokio::task::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv_sent = Arc::new(AtomicU64::new(0));
    let srv_recv = Arc::new(AtomicU64::new(0));
    let session_closed = Arc::new(AtomicBool::new(false));

    let sent_c = srv_sent.clone();
    let recv_c = srv_recv.clone();
    let closed_c = session_closed.clone();

    let handle = tokio::spawn(async move {
        let payload = Arc::new(vec![0xABu8; 32_768]);
        while let Ok((mut stream, _)) = listener.accept().await {
            let sent = sent_c.clone();
            let recv = recv_c.clone();
            let closed = closed_c.clone();
            let payload = payload.clone();
            tokio::spawn(async move {
                let mut hdr = Vec::with_capacity(1024);
                let mut tmp = [0u8; 2048];
                let mut body_start = None;
                while hdr.len() < 8192 {
                    match stream.read(&mut tmp).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => {
                            hdr.extend_from_slice(&tmp[..n]);
                            if let Some(pos) = hdr.windows(4).position(|w| w == b"\r\n\r\n") {
                                body_start = Some(pos + 4);
                                break;
                            }
                        }
                    }
                }
                let Some(bstart) = body_start else { return };
                let req_head = String::from_utf8_lossy(&hdr[..bstart]).to_string();

                if req_head.starts_with("GET /speed/dovalid") {
                    let body = "1-test-session-uuid-1234";
                    let chunk = format!("{:x}\r\n{body}\r\n0\r\n\r\n", body.len());
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{chunk}"
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                } else if req_head.starts_with("POST /speed/dovalid") {
                    closed.store(true, Ordering::SeqCst);
                    let resp =
                        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK";
                    let _ = stream.write_all(resp.as_bytes()).await;
                } else if req_head.starts_with("GET /speed/File(1G).dl") {
                    let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: 1073741824\r\nConnection: close\r\n\r\n";
                    if stream.write_all(resp.as_bytes()).await.is_err() {
                        return;
                    }
                    let start = Instant::now();
                    let mut conn_sent = 0u64;
                    loop {
                        match stream.write(&payload).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                conn_sent += n as u64;
                                sent.fetch_add(n as u64, Ordering::Relaxed);
                                let expected_elapsed = Duration::from_secs_f64(
                                    conn_sent as f64 / dl_bytes_per_sec_per_conn as f64,
                                );
                                let actual = start.elapsed();
                                if expected_elapsed > actual {
                                    tokio::time::sleep(expected_elapsed - actual).await;
                                }
                            }
                        }
                    }
                } else if req_head.starts_with("POST /speed/doAnalsLoad.do") {
                    let initial = hdr.len().saturating_sub(bstart) as u64;
                    recv.fetch_add(initial, Ordering::Relaxed);
                    let start = Instant::now();
                    let mut conn_recv = initial;
                    let mut buf = [0u8; 32_768];
                    loop {
                        match stream.read(&mut buf).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                conn_recv += n as u64;
                                recv.fetch_add(n as u64, Ordering::Relaxed);
                                let expected_elapsed = Duration::from_secs_f64(
                                    conn_recv as f64 / ul_bytes_per_sec_per_conn as f64,
                                );
                                let actual = start.elapsed();
                                if expected_elapsed > actual {
                                    tokio::time::sleep(expected_elapsed - actual).await;
                                }
                            }
                        }
                    }
                }
            });
        }
    });

    (port, srv_sent, srv_recv, session_closed, handle)
}

#[tokio::test]
async fn speedtest_multithread_throughput_accuracy_and_session_cleanup() {
    // 4 download threads * 2.5 MB/s = 10 MB/s = 80 Mbps exact target
    // 2 upload threads * 2.5 MB/s = 5 MB/s = 40 Mbps exact target
    let (port, _srv_sent, _srv_recv, session_closed, handle) =
        spawn_mock_speed_server(2_500_000, 2_500_000).await;

    let node = Node {
        id: "sd_local_mock".into(),
        ip: "127.0.0.1".into(),
        port,
        name: "本地可控测速节点".into(),
        province: "测试".into(),
        city: "本地".into(),
        isp: "Mock".into(),
    };

    let cfg = SpeedTestConfig {
        download_threads: 4,
        upload_threads: 2,
        duration_secs: 3,
        warmup_secs: 1,
        connect_timeout_secs: 3,
        latency_count: 4,
        batch_concurrency: 8,
        mode: TestMode::Full,
        bandwidth_hint_mbps: 200,
        max_traffic_mb: None,
    };

    let cancel = CancellationToken::new();
    let res = run_speedtest(
        "acc_test".into(),
        node,
        cfg,
        "TS0123456789ABCDEF".into(),
        "TestRunner".into(),
        cancel,
        true,
        |_| {},
    )
    .await
    .expect("speedtest must succeed");

    // Verify no 0.5x halving and no severe end-of-test attenuation
    assert!(
        res.download_avg_mbps >= 55.0 && res.download_avg_mbps <= 115.0,
        "expected download ~80 Mbps, got {:.2} Mbps",
        res.download_avg_mbps
    );
    assert!(
        res.upload_avg_mbps >= 25.0 && res.upload_avg_mbps <= 75.0,
        "expected upload ~40 Mbps, got {:.2} Mbps",
        res.upload_avg_mbps
    );
    assert!(res.download_peak_mbps >= res.download_avg_mbps);
    assert!(res.upload_peak_mbps >= res.upload_avg_mbps);
    assert!(res.bytes_downloaded > 10_000_000);
    assert!(res.bytes_uploaded > 4_000_000);
    assert_eq!(res.total_bytes, res.bytes_downloaded + res.bytes_uploaded);
    assert_eq!(res.latency.probe_method, LatencyProbeMethod::TcpConnect);
    assert!(res.latency.icmp_loss_pct.is_none());
    assert!(res.samples.iter().any(|s| s.is_warmup));
    assert!(res.samples.iter().any(|s| !s.is_warmup));
    assert!(
        session_closed.load(Ordering::SeqCst),
        "session must close cleanly"
    );

    handle.abort();
}

#[tokio::test]
async fn speedtest_cancellation_aborts_cleanly_and_closes_session() {
    let (port, _, _, session_closed, handle) = spawn_mock_speed_server(2_000_000, 2_000_000).await;

    let node = Node {
        id: "sd_local_cancel".into(),
        ip: "127.0.0.1".into(),
        port,
        name: "取消测试节点".into(),
        province: "测试".into(),
        city: "本地".into(),
        isp: "Mock".into(),
    };

    let cfg = SpeedTestConfig {
        download_threads: 2,
        upload_threads: 2,
        duration_secs: 20,
        warmup_secs: 1,
        connect_timeout_secs: 3,
        latency_count: 2,
        batch_concurrency: 8,
        mode: TestMode::DownloadOnly,
        bandwidth_hint_mbps: 200,
        max_traffic_mb: None,
    };

    let cancel = CancellationToken::new();
    let cancel_trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(600)).await;
        cancel_trigger.cancel();
    });

    let started = Instant::now();
    let err = run_speedtest(
        "cancel_test".into(),
        node,
        cfg,
        "TS0123456789ABCDEF".into(),
        "TestRunner".into(),
        cancel,
        true,
        |_| {},
    )
    .await
    .unwrap_err();

    assert!(err.to_string().contains("取消"));
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "cancellation took too long"
    );
    assert!(
        session_closed.load(Ordering::SeqCst),
        "cancelled run must still close session"
    );

    handle.abort();
}
