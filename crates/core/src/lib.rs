pub mod auto_select;
pub mod batch;
pub mod config;
pub mod engine;
pub mod error;
pub mod latency;
pub mod nodes;
pub mod tasks;
pub mod units;

pub const APP_NAME: &str = "SpeedDeck";
pub const APP_CN_NAME: &str = "测速台";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_URL: &str = "https://github.com/ZikQ-Shmily/SpeedDeck";

pub use auto_select::{
    auto_select_best_node, detect_user_geo, normalize_city, normalize_isp, normalize_province,
    rank_auto_candidates, AutoSelectResult, UserGeoInfo,
};
pub use batch::{
    run_batch_latency, sort_nodes_by_latency, BatchLatencyProgress, BatchLatencySummary,
    BatchNodeResult, BatchNodeStatus, LatencySortOrder,
};
pub use config::{generate_device_id, AppSettings, SpeedTestConfig, TestMode, ThemeMode};
pub use engine::{
    close_session, compute_session_token, open_download_stream, open_session, open_upload_stream,
    run_speedtest, SlidingWindowRate, SpeedPhase, SpeedSample, SpeedTestProgress, SpeedTestResult,
};
pub use error::{Result, SpeedDeckError};
pub use latency::{
    compute_latency_stats, measure_node_latency, probe_tcp_once, LatencyProbeMethod, LatencyResult,
    ProbeFailure,
};
pub use nodes::{
    is_allowed_public_ip, validate_and_normalize_nodes, Node, NodeCatalogMeta, NodeFilter,
    NodeManager, NodeSourceMode, RefreshOutcome, ValidationPolicy, ValidationReport,
    EMBEDDED_NODES_JSON, OFFICIAL_NODE_LIST_URL,
};
pub use tasks::{BatchTaskState, RealtimeEvent, SpeedTaskState, TaskManager, TaskSnapshot};
pub use units::{bytes_to_mbps, format_bytes, SpeedUnit};
