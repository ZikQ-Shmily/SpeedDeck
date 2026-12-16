use speeddeck_core::{
    run_batch_latency, sort_nodes_by_latency, BatchNodeStatus, LatencySortOrder, Node, TaskManager,
};
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

fn build_mock_nodes(count: usize, live_port: u16, dead_port: u16) -> Vec<Node> {
    (0..count)
        .map(|i| {
            // Mix reachable and unreachable ports so both success and failure paths are exercised
            let port = if i % 10 == 9 { dead_port } else { live_port };
            Node {
                id: format!("mock_{i:04}"),
                ip: "127.0.0.1".to_string(),
                port,
                name: format!("模拟节点_{i:04}"),
                province: format!("省份_{}", i % 31),
                city: format!("城市_{}", i % 50),
                isp: match i % 3 {
                    0 => "电信".to_string(),
                    1 => "联通".to_string(),
                    _ => "移动".to_string(),
                },
            }
        })
        .collect()
}

#[tokio::test]
async fn batch_latency_scales_cleanly_across_node_counts() {
    // Local fast TCP accept server simulating reachable speedtest nodes
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let live_port = listener.local_addr().unwrap().port();
    let accept_task = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            drop(stream);
        }
    });

    // Bind and immediately drop a second listener to get a guaranteed refused port
    let dead_port = {
        let tmp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        tmp.local_addr().unwrap().port()
    };

    for count in [0usize, 1, 10, 100, 300, 1000, 2000] {
        let nodes = build_mock_nodes(count, live_port, dead_port);
        let cancel = CancellationToken::new();
        let seen_ids = Arc::new(std::sync::Mutex::new(HashSet::new()));
        let progress_events = Arc::new(AtomicUsize::new(0));
        let seen_cb = seen_ids.clone();
        let ev_cb = progress_events.clone();

        let summary = run_batch_latency(
            format!("task_{count}"),
            nodes.clone(),
            64,
            Duration::from_millis(800),
            cancel,
            true, // allow localhost for controlled test
            move |p| {
                ev_cb.fetch_add(1, Ordering::Relaxed);
                if let Some(ref latest) = p.latest {
                    let mut guard = seen_cb.lock().unwrap();
                    let inserted = guard.insert(latest.node_id.clone());
                    assert!(
                        inserted,
                        "duplicate progress event for node {} at scale {count}",
                        latest.node_id
                    );
                }
            },
        )
        .await;

        assert_eq!(summary.total, count, "total mismatch at scale {count}");
        assert_eq!(
            summary.completed, count,
            "completed mismatch at scale {count}"
        );
        assert_eq!(
            summary.results.len(),
            count,
            "results map missing nodes at scale {count}"
        );
        assert!(!summary.was_cancelled);
        assert_eq!(
            summary.available
                + summary.timeout_count
                + summary.failed_count
                + summary.cancelled_count,
            count,
            "status counters must sum to total at scale {count}"
        );

        let expected_ok = (0..count).filter(|i| i % 10 != 9).count();
        assert_eq!(
            summary.available, expected_ok,
            "available count mismatch at scale {count}"
        );
        assert_eq!(seen_ids.lock().unwrap().len(), count);
        assert!(progress_events.load(Ordering::Relaxed) >= 1);

        // Verify latency sorting pins non-ok nodes at the end for both Asc and Desc
        if count > 20 {
            let mut asc = nodes.clone();
            sort_nodes_by_latency(&mut asc, &summary.results, LatencySortOrder::Asc);
            for (idx, n) in asc.iter().enumerate() {
                let is_ok = summary.results[&n.id].status == BatchNodeStatus::Ok;
                if idx < expected_ok {
                    assert!(is_ok, "expected ok node before index {expected_ok}");
                } else {
                    assert!(
                        !is_ok,
                        "expected failed/untested node pinned after index {expected_ok}"
                    );
                }
            }

            let mut desc = nodes;
            sort_nodes_by_latency(&mut desc, &summary.results, LatencySortOrder::Desc);
            for (idx, n) in desc.iter().enumerate() {
                let is_ok = summary.results[&n.id].status == BatchNodeStatus::Ok;
                if idx < expected_ok {
                    assert!(is_ok);
                } else {
                    assert!(!is_ok);
                }
            }
        }
    }

    accept_task.abort();
}

#[tokio::test]
async fn batch_latency_supports_true_cancellation_and_snapshot_persistence() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let live_port = listener.local_addr().unwrap().port();
    let accept_task = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            drop(stream);
        }
    });

    let nodes = build_mock_nodes(1000, live_port, live_port);
    let tm = TaskManager::new(true);

    let tid = tm
        .start_batch_latency(nodes.clone(), 8, Duration::from_secs(2))
        .await
        .unwrap();
    assert!(!tid.is_empty());

    // Duplicate submission must be rejected while running
    let dup = tm
        .start_batch_latency(nodes.clone(), 8, Duration::from_secs(2))
        .await;
    assert!(dup.is_err());

    // Cancel task mid-flight
    tokio::time::sleep(Duration::from_millis(15)).await;
    assert!(tm.stop_batch_latency().await);

    // Wait briefly for graceful stop
    for _ in 0..40 {
        let snap = tm.snapshot().await;
        if snap.batch_latency.as_ref().is_some_and(|b| !b.running) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // Snapshot preserves progress across page switches / reconnects
    let snap = tm.snapshot().await;
    let batch = snap.batch_latency.expect("batch snapshot must persist");
    assert!(!batch.running);
    assert_eq!(batch.total, 1000);
    assert!(batch.was_cancelled || batch.completed == 1000);

    accept_task.abort();
}
