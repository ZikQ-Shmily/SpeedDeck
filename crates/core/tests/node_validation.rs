use speeddeck_core::{
    is_allowed_public_ip, validate_and_normalize_nodes, NodeManager, NodeSourceMode,
    ValidationPolicy, EMBEDDED_NODES_JSON,
};
use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn make_raw_catalog(count: usize, ip_prefix: &str) -> String {
    let mut items = Vec::with_capacity(count);
    for i in 0..count {
        let a = (i / 250) + 1;
        let b = (i % 250) + 1;
        items.push(format!(
            r#"{{"ip":"{ip_prefix}.{a}.{b}","port":"65499","name":"测试节点{i}","p":"广东","c":"广州","o":"联通"}}"#
        ));
    }
    format!("[{}]", items.join(","))
}

#[test]
fn embedded_official_ios_snapshot_is_valid_and_populated() {
    let policy = ValidationPolicy::default();
    let (nodes, report) = validate_and_normalize_nodes(EMBEDDED_NODES_JSON, None, &policy)
        .expect("embedded nodes valid");
    assert!(
        nodes.len() >= 500,
        "expected >= 500 nodes, got {}",
        nodes.len()
    );
    assert_eq!(report.invalid_count, 0);
    assert_eq!(report.duplicate_count, 0);
    for n in &nodes {
        let ip: IpAddr = n.ip.parse().unwrap();
        assert!(is_allowed_public_ip(ip), "non-public IP leaked: {}", n.ip);
        assert!(!n.isp.is_empty(), "isp should be normalized/inferred");
    }
}

#[test]
fn rejects_empty_corrupted_truncated_and_invalid_entries() {
    let policy = ValidationPolicy {
        min_nodes: 1,
        max_invalid_ratio: 0.0,
        ..Default::default()
    };

    // Empty / whitespace
    assert!(validate_and_normalize_nodes("", None, &policy).is_err());
    assert!(validate_and_normalize_nodes("   ", None, &policy).is_err());
    // Empty array
    assert!(validate_and_normalize_nodes("[]", None, &policy).is_err());
    // Corrupted / truncated JSON
    assert!(validate_and_normalize_nodes("[{\"ip\":\"1.1.1.1\"", None, &policy).is_err());
    assert!(validate_and_normalize_nodes("not-json", None, &policy).is_err());

    // Invalid IP syntax
    let bad_ip =
        r#"[{"ip":"999.999.1.1","port":"65499","name":"坏节点","p":"北京","c":"北京","o":"电信"}]"#;
    assert!(validate_and_normalize_nodes(bad_ip, None, &policy).is_err());

    // Blocked private / loopback / link-local / CGNAT / IPv6 ULA addresses
    for forbidden in [
        "127.0.0.1",
        "10.0.0.1",
        "172.16.5.4",
        "192.168.1.10",
        "169.254.1.1",
        "100.64.0.5",
        "0.0.0.0",
        "::1",
        "fe80::1",
        "fc00::1",
    ] {
        let ip: IpAddr = forbidden.parse().unwrap();
        assert!(!is_allowed_public_ip(ip), "{forbidden} must be blocked");
        let json = format!(
            r#"[{{"ip":"{forbidden}","port":"65499","name":"非法节点","p":"北京","c":"北京","o":"电信"}}]"#
        );
        assert!(validate_and_normalize_nodes(&json, None, &policy).is_err());
    }

    // Invalid port
    let bad_port =
        r#"[{"ip":"124.74.52.254","port":"0","name":"零端口","p":"上海","c":"上海","o":"电信"}]"#;
    assert!(validate_and_normalize_nodes(bad_port, None, &policy).is_err());
    let huge_port = r#"[{"ip":"124.74.52.254","port":"70000","name":"超范围端口","p":"上海","c":"上海","o":"电信"}]"#;
    assert!(validate_and_normalize_nodes(huge_port, None, &policy).is_err());

    // Missing required fields
    let missing_name =
        r#"[{"ip":"124.74.52.254","port":"65499","p":"上海","c":"上海","o":"电信"}]"#;
    assert!(validate_and_normalize_nodes(missing_name, None, &policy).is_err());
    let missing_prov =
        r#"[{"ip":"124.74.52.254","port":"65499","name":"上海电信","c":"上海","o":"电信"}]"#;
    assert!(validate_and_normalize_nodes(missing_prov, None, &policy).is_err());
}

#[test]
fn detects_duplicates_count_anomalies_and_massive_address_churn() {
    // Duplicate detection
    let dup_json = r#"[
        {"ip":"124.74.52.254","port":"65499","name":"上海电信1","p":"上海","c":"上海","o":"电信"},
        {"ip":"124.74.52.254","port":"65499","name":"上海电信2","p":"上海","c":"上海","o":"电信"},
        {"ip":"210.51.57.10","port":"65499","name":"上海联通","p":"上海","c":"上海","o":"联通"}
    ]"#;
    let lenient = ValidationPolicy {
        min_nodes: 1,
        reject_duplicates: false,
        ..Default::default()
    };
    let (deduped, rep) = validate_and_normalize_nodes(dup_json, None, &lenient).unwrap();
    assert_eq!(deduped.len(), 2);
    assert_eq!(rep.duplicate_count, 1);

    let strict = ValidationPolicy {
        min_nodes: 1,
        reject_duplicates: true,
        ..Default::default()
    };
    assert!(validate_and_normalize_nodes(dup_json, None, &strict).is_err());

    // Build previous 100-node catalog
    let prev_json = make_raw_catalog(100, "120.50");
    let policy = ValidationPolicy::default();
    let (prev_nodes, _) = validate_and_normalize_nodes(&prev_json, None, &policy).unwrap();

    // Anomaly 1: sudden count drop (< 50%)
    let dropped_json = make_raw_catalog(30, "120.50");
    let drop_err =
        validate_and_normalize_nodes(&dropped_json, Some(&prev_nodes), &policy).unwrap_err();
    assert!(drop_err.to_string().contains("节点数量变动异常"));

    // Anomaly 2: massive address churn (100 nodes, 0% overlap!)
    let shifted_json = make_raw_catalog(100, "121.60");
    let churn_err =
        validate_and_normalize_nodes(&shifted_json, Some(&prev_nodes), &policy).unwrap_err();
    assert!(churn_err.to_string().contains("大规模节点地址变动"));
}

#[tokio::test]
async fn manager_handles_etag_304_update_failure_and_rollback() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let v1_json = Arc::new(make_raw_catalog(60, "114.80"));
    let v2_json = Arc::new(make_raw_catalog(65, "114.80"));
    let stage = Arc::new(AtomicUsize::new(0));

    let v1_c = v1_json.clone();
    let v2_c = v2_json.clone();
    let stage_c = stage.clone();

    let server = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let v1 = v1_c.clone();
            let v2 = v2_c.clone();
            let st = stage_c.clone();
            tokio::spawn(async move {
                let mut req_buf = [0u8; 4096];
                let n = stream.read(&mut req_buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&req_buf[..n]).to_string();
                let mode = st.load(Ordering::SeqCst);

                let resp = match mode {
                    0 => format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nETag: \"v1\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        v1.len(),
                        v1
                    ),
                    1 => {
                        if req.contains("if-none-match: \"v1\"") || req.contains("If-None-Match: \"v1\"") {
                            "HTTP/1.1 304 Not Modified\r\nETag: \"v1\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                        } else {
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nETag: \"v1\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                v1.len(),
                                v1
                            )
                        }
                    }
                    2 => format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nETag: \"v2\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        v2.len(),
                        v2
                    ),
                    _ => "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 5\r\nConnection: close\r\n\r\nerror".to_string(),
                };
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    let tmp_dir =
        std::env::temp_dir().join(format!("speeddeck_nodes_test_{}", uuid::Uuid::new_v4()));
    let policy = ValidationPolicy {
        min_prev_for_anomaly: 1000, // allow initial embedded -> 60 test catalog transition
        ..Default::default()
    };
    let manager =
        NodeManager::with_options(&tmp_dir, format!("http://{addr}/nodes.json"), policy).unwrap();

    // Initially uses embedded snapshot
    let initial_meta = manager.metadata().await;
    assert_eq!(initial_meta.source_mode, NodeSourceMode::EmbeddedSnapshot);
    assert!(initial_meta.total_nodes >= 500);

    // Stage 0: fetch v1 (60 nodes)
    let r1 = manager.refresh(true).await.unwrap();
    assert!(r1.updated);
    assert_eq!(r1.total_nodes, 60);
    assert_eq!(r1.meta.source_mode, NodeSourceMode::Online);

    // Stage 1: conditional GET -> HTTP 304 Not Modified
    stage.store(1, Ordering::SeqCst);
    let r304 = manager.refresh(false).await.unwrap();
    assert!(!r304.updated);
    assert!(r304.not_modified);
    assert_eq!(r304.total_nodes, 60);

    // Stage 2: fetch v2 (65 nodes), creating rollback backup of v1
    stage.store(2, Ordering::SeqCst);
    let r2 = manager.refresh(false).await.unwrap();
    assert!(r2.updated);
    assert_eq!(r2.total_nodes, 65);
    assert!(r2.meta.can_rollback);

    // Stage 3: upstream returns HTTP 500 -> keeps v2 intact!
    stage.store(3, Ordering::SeqCst);
    assert!(manager.refresh(false).await.is_err());
    assert_eq!(manager.all_nodes().await.len(), 65);
    assert!(manager.metadata().await.last_error.is_some());

    // Rollback restores v1 (60 nodes)
    let rb = manager.rollback().await.unwrap();
    assert_eq!(rb.total_nodes, 60);

    server.abort();
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
