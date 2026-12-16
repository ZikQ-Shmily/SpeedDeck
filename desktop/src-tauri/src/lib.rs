use chrono::{DateTime, Utc};
use serde::Serialize;
use speeddeck_core::{
    auto_select_best_node, AppSettings, AutoSelectResult, Node, NodeCatalogMeta, NodeManager,
    RefreshOutcome, SpeedTestConfig, SpeedTestResult, TaskManager, TaskSnapshot, APP_NAME,
    APP_VERSION, OFFICIAL_NODE_LIST_URL, REPO_URL,
};
use speeddeck_storage::{HistoryQuery, Storage};
use std::sync::Arc;
use std::time::Duration;
use tauri::{Emitter, Manager, State};
use tokio_util::sync::CancellationToken;

struct DesktopState {
    node_manager: Arc<NodeManager>,
    storage: Storage,
    task_manager: Arc<TaskManager>,
}

#[derive(Serialize)]
struct SystemInfo {
    app_name: &'static str,
    version: &'static str,
    runtime_mode: &'static str,
    executor_label: String,
    repo_url: &'static str,
    node_source_url: &'static str,
}

#[derive(Serialize)]
struct NodesPayload {
    nodes: Vec<Node>,
    meta: NodeCatalogMeta,
    favorites: Vec<String>,
}

#[derive(Serialize)]
struct BatchStartOut {
    task_id: String,
    total: usize,
}

#[derive(Serialize)]
struct UpdateCheckResult {
    current_version: &'static str,
    latest_version: Option<String>,
    has_update: bool,
    release_url: String,
    message: String,
}

#[tauri::command]
fn get_system_info() -> SystemInfo {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    SystemInfo {
        app_name: APP_NAME,
        version: APP_VERSION,
        runtime_mode: "desktop",
        executor_label: format!("Desktop ({os}/{arch})"),
        repo_url: REPO_URL,
        node_source_url: OFFICIAL_NODE_LIST_URL,
    }
}

#[tauri::command]
async fn get_nodes(state: State<'_, DesktopState>) -> Result<NodesPayload, String> {
    let nodes = state.node_manager.all_nodes().await;
    let meta = state.node_manager.metadata().await;
    let favorites = state
        .storage
        .list_favorites()
        .map_err(|e| e.to_string())?
        .into_iter()
        .collect();
    Ok(NodesPayload {
        nodes,
        meta,
        favorites,
    })
}

#[tauri::command]
async fn refresh_nodes(
    state: State<'_, DesktopState>,
    force: bool,
) -> Result<RefreshOutcome, String> {
    state
        .node_manager
        .refresh(force)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn rollback_nodes(state: State<'_, DesktopState>) -> Result<NodesPayload, String> {
    state
        .node_manager
        .rollback()
        .await
        .map_err(|e| e.to_string())?;
    get_nodes(state).await
}

#[tauri::command]
async fn clear_node_cache(state: State<'_, DesktopState>) -> Result<NodesPayload, String> {
    state
        .node_manager
        .clear_cache()
        .await
        .map_err(|e| e.to_string())?;
    get_nodes(state).await
}

#[tauri::command]
async fn auto_select_node(state: State<'_, DesktopState>) -> Result<AutoSelectResult, String> {
    let nodes = state.node_manager.all_nodes().await;
    Ok(auto_select_best_node(&nodes, None, CancellationToken::new()).await)
}

#[tauri::command]
async fn toggle_favorite(state: State<'_, DesktopState>, node_id: String) -> Result<bool, String> {
    if state.node_manager.get_by_id(&node_id).await.is_none() {
        return Err("无效的节点标识".into());
    }
    state
        .storage
        .toggle_favorite(&node_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn start_speedtest(
    state: State<'_, DesktopState>,
    node_id: String,
    config: Option<SpeedTestConfig>,
) -> Result<String, String> {
    let node = state
        .node_manager
        .get_by_id(&node_id)
        .await
        .ok_or_else(|| "仅允许对官方节点库中已校验的节点执行测速".to_string())?;
    let settings = state.storage.load_settings().unwrap_or_default();
    let cfg = config.unwrap_or(settings.test_config).clamped();
    let storage_cb = state.storage.clone();
    let executor_label = format!(
        "Desktop ({}/{})",
        std::env::consts::OS,
        std::env::consts::ARCH
    );

    state
        .task_manager
        .start_speedtest(node, cfg, settings.device_id, executor_label, move |res| {
            let _ = storage_cb.insert_history(&res);
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn stop_speedtest(state: State<'_, DesktopState>) -> Result<bool, String> {
    Ok(state.task_manager.stop_speedtest().await)
}

#[tauri::command]
async fn start_batch_latency(
    state: State<'_, DesktopState>,
    node_ids: Option<Vec<String>>,
    concurrency: Option<usize>,
) -> Result<BatchStartOut, String> {
    let targets = match node_ids {
        Some(ref ids) if !ids.is_empty() => state.node_manager.get_by_ids(ids).await,
        _ => state.node_manager.all_nodes().await,
    };
    if targets.is_empty() {
        return Err("没有可探测的有效节点".into());
    }
    let settings = state.storage.load_settings().unwrap_or_default();
    let conc = concurrency
        .unwrap_or(settings.test_config.batch_concurrency)
        .clamp(1, 128);
    let timeout = Duration::from_secs(settings.test_config.connect_timeout_secs.clamp(1, 5));
    let total = targets.len();

    let task_id = state
        .task_manager
        .start_batch_latency(targets, conc, timeout)
        .await
        .map_err(|e| e.to_string())?;
    Ok(BatchStartOut { task_id, total })
}

#[tauri::command]
async fn stop_batch_latency(state: State<'_, DesktopState>) -> Result<bool, String> {
    Ok(state.task_manager.stop_batch_latency().await)
}

#[tauri::command]
async fn get_task_snapshot(state: State<'_, DesktopState>) -> Result<TaskSnapshot, String> {
    Ok(state.task_manager.snapshot().await)
}

#[tauri::command]
fn list_history(
    state: State<'_, DesktopState>,
    keyword: Option<String>,
    node_id: Option<String>,
    from: Option<String>,
    to: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<SpeedTestResult>, String> {
    let query = HistoryQuery {
        node_id,
        keyword,
        from: from
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.with_timezone(&Utc)),
        to: to
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.with_timezone(&Utc)),
        limit,
        offset: None,
    };
    state
        .storage
        .list_history(&query)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_history(state: State<'_, DesktopState>, id: String) -> Result<bool, String> {
    state.storage.delete_history(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn clear_history(state: State<'_, DesktopState>) -> Result<usize, String> {
    state.storage.clear_history().map_err(|e| e.to_string())
}

#[tauri::command]
fn export_history_csv(state: State<'_, DesktopState>, hide_ip: bool) -> Result<String, String> {
    state
        .storage
        .export_history_csv(&HistoryQuery::default(), hide_ip)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_settings(state: State<'_, DesktopState>) -> Result<AppSettings, String> {
    state.storage.load_settings().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_settings(
    state: State<'_, DesktopState>,
    mut settings: AppSettings,
) -> Result<AppSettings, String> {
    settings.test_config = settings.test_config.clamped();
    state
        .storage
        .save_settings(&settings)
        .map_err(|e| e.to_string())?;
    Ok(settings)
}

#[tauri::command]
async fn check_update() -> Result<UpdateCheckResult, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    let url = "https://api.github.com/repos/ZikQ-Shmily/SpeedDeck/releases/latest";
    match client
        .get(url)
        .header("User-Agent", format!("SpeedDeck/{APP_VERSION}"))
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            let val: serde_json::Value = resp.json().await.unwrap_or_default();
            let tag = val
                .get("tag_name")
                .and_then(|v| v.as_str())
                .map(ToString::to_string);
            let release_url = val
                .get("html_url")
                .and_then(|v| v.as_str())
                .unwrap_or("https://github.com/ZikQ-Shmily/SpeedDeck/releases")
                .to_string();
            let has_update = tag
                .as_deref()
                .map(|t| t.trim_start_matches('v') != APP_VERSION)
                .unwrap_or(false);
            let message = match &tag {
                Some(t) if has_update => format!("发现新版本 {t}（当前 v{APP_VERSION}）"),
                Some(t) => format!("当前已是最新版本 ({t})"),
                None => format!("当前版本 v{APP_VERSION}"),
            };
            Ok(UpdateCheckResult {
                current_version: APP_VERSION,
                latest_version: tag,
                has_update,
                release_url,
                message,
            })
        }
        _ => Ok(UpdateCheckResult {
            current_version: APP_VERSION,
            latest_version: None,
            has_update: false,
            release_url: format!("{REPO_URL}/releases"),
            message: format!("当前版本 v{APP_VERSION}（暂无法连接 GitHub Releases）"),
        }),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("SpeedDeck"));
            std::fs::create_dir_all(&data_dir)?;

            let node_manager = Arc::new(NodeManager::new(&data_dir).map_err(|e| e.to_string())?);
            let storage =
                Storage::open(data_dir.join("speeddeck.db")).map_err(|e| e.to_string())?;
            let task_manager = Arc::new(TaskManager::new(false));
            let settings = storage.load_settings().unwrap_or_default();

            // Forward realtime core events to Tauri frontend window
            let app_handle = app.handle().clone();
            let mut rx = task_manager.subscribe();
            tauri::async_runtime::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(ev) => {
                            let _ = app_handle.emit("speeddeck-event", &ev);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    }
                }
            });

            // Non-blocking background node update check on startup
            if settings.auto_refresh_nodes {
                let nm = node_manager.clone();
                let interval_hours = settings.node_refresh_interval_hours;
                tauri::async_runtime::spawn(async move {
                    if nm.is_refresh_due(interval_hours).await {
                        let _ = nm.refresh(false).await;
                    }
                });
            }

            app.manage(DesktopState {
                node_manager,
                storage,
                task_manager,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_system_info,
            get_nodes,
            refresh_nodes,
            rollback_nodes,
            clear_node_cache,
            auto_select_node,
            toggle_favorite,
            start_speedtest,
            stop_speedtest,
            start_batch_latency,
            stop_batch_latency,
            get_task_snapshot,
            list_history,
            delete_history,
            clear_history,
            export_history_csv,
            get_settings,
            save_settings,
            check_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running SpeedDeck desktop application");
}
