use chrono::Utc;
use speeddeck_core::{
    AppSettings, LatencyProbeMethod, LatencyResult, Node, SpeedTestResult, TestMode,
};
use speeddeck_storage::{auth, HistoryQuery, Storage};

fn sample_result(id: &str) -> SpeedTestResult {
    SpeedTestResult {
        id: id.to_string(),
        created_at: Utc::now(),
        node: Node {
            id: "sd_123456789abc".into(),
            ip: "124.74.52.254".into(),
            port: 65499,
            name: "上海电信".into(),
            province: "上海".into(),
            city: "上海".into(),
            isp: "电信".into(),
        },
        mode: TestMode::Full,
        download_avg_mbps: 412.5,
        download_peak_mbps: 486.2,
        upload_avg_mbps: 58.3,
        upload_peak_mbps: 66.1,
        latency: LatencyResult {
            avg_ms: Some(18.4),
            min_ms: Some(15.2),
            max_ms: Some(22.1),
            jitter_ms: Some(1.6),
            sent: 6,
            succeeded: 6,
            failed: 0,
            tcp_fail_rate_pct: 0.0,
            icmp_loss_pct: None,
            probe_method: LatencyProbeMethod::TcpConnect,
            samples_ms: vec![15.2, 18.0, 20.1, 22.1, 17.5, 17.5],
        },
        duration_secs: 18.2,
        bytes_downloaded: 412_000_000,
        bytes_uploaded: 58_000_000,
        total_bytes: 470_000_000,
        samples: vec![],
        executor_label: "Desktop (macos/aarch64)".into(),
        status: "completed".into(),
    }
}

#[test]
fn history_favorites_settings_and_csv_privacy_masking() {
    let storage = Storage::open_in_memory().unwrap();

    // History CRUD
    let r1 = sample_result("rec_1");
    storage.insert_history(&r1).unwrap();
    let list = storage.list_history(&HistoryQuery::default()).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].node.name, "上海电信");

    // CSV export hides IP when hide_ip = true
    let csv_hidden = storage
        .export_history_csv(&HistoryQuery::default(), true)
        .unwrap();
    assert!(csv_hidden.contains("[hidden]"));
    assert!(!csv_hidden.contains("124.74.52.254"));

    let csv_visible = storage
        .export_history_csv(&HistoryQuery::default(), false)
        .unwrap();
    assert!(csv_visible.contains("124.74.52.254:65499"));

    assert!(storage.delete_history("rec_1").unwrap());
    assert!(storage
        .list_history(&HistoryQuery::default())
        .unwrap()
        .is_empty());

    // Favorites
    assert!(storage.toggle_favorite("sd_123456789abc").unwrap());
    assert!(storage
        .list_favorites()
        .unwrap()
        .contains("sd_123456789abc"));
    assert!(!storage.toggle_favorite("sd_123456789abc").unwrap());
    assert!(storage.list_favorites().unwrap().is_empty());

    // Settings
    let mut settings = AppSettings::default();
    settings.test_config.download_threads = 12;
    storage.save_settings(&settings).unwrap();
    let loaded = storage.load_settings().unwrap();
    assert_eq!(loaded.test_config.download_threads, 12);
}

#[test]
fn argon2_auth_rejects_weak_passwords_and_manages_sessions() {
    let storage = Storage::open_in_memory().unwrap();
    assert!(!storage.has_any_user().unwrap());

    // Reject weak passwords
    assert!(storage.create_admin_user("admin", "12345678").is_err());
    assert!(storage.create_admin_user("admin", "admin123").is_err());
    assert!(storage.create_admin_user("admin", "short1").is_err());
    assert!(storage.create_admin_user("admin", "onlyletters").is_err());

    // Accept strong password
    let user = storage
        .create_admin_user("admin", "SpeedDeck#2026!")
        .unwrap();
    assert!(storage.has_any_user().unwrap());
    assert!(auth::verify_password(
        "SpeedDeck#2026!",
        &user.password_hash
    ));
    assert!(!auth::verify_password("wrong-pass", &user.password_hash));

    // Session lifecycle
    let (raw_token, sess) = storage.create_session(user.id, 24).unwrap();
    let verified = storage.validate_session(&raw_token).unwrap().unwrap();
    assert_eq!(verified.username, "admin");
    assert_eq!(verified.csrf_token, sess.csrf_token);

    // Revoking password invalidates active sessions
    storage
        .update_user_password(user.id, "NewStrong#2026!")
        .unwrap();
    assert!(storage.validate_session(&raw_token).unwrap().is_none());
}
