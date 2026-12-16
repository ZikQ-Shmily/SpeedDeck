export type SpeedUnit = 'mbps' | 'gbps' | 'mbps_bytes' | 'gbps_bytes';
export type TestMode = 'full' | 'download_only' | 'upload_only';
export type ThemeMode = 'system' | 'light' | 'dark';
export type NodeSourceMode = 'online' | 'cached' | 'embedded_snapshot';
export type SpeedPhase =
  | 'preparing'
  | 'latency'
  | 'download'
  | 'upload'
  | 'completed'
  | 'cancelled'
  | 'failed';
export type BatchNodeStatus = 'ok' | 'timeout' | 'failed' | 'cancelled';
export type LatencySortOrder = 'none' | 'asc' | 'desc';

export interface NodeItem {
  id: string;
  ip: string;
  port: number;
  name: string;
  province: string;
  city: string;
  isp: string;
}

export interface NodeCatalogMeta {
  total_nodes: number;
  province_count: number;
  isp_count: number;
  provinces: string[];
  isps: string[];
  last_updated_at: string | null;
  last_checked_at: string | null;
  source_url: string;
  source_mode: NodeSourceMode;
  etag: string | null;
  last_modified: string | null;
  sha256: string;
  can_rollback: boolean;
  last_error: string | null;
}

export interface NodesPayload {
  nodes: NodeItem[];
  meta: NodeCatalogMeta;
  favorites: string[];
}

export interface RefreshOutcome {
  updated: boolean;
  not_modified: boolean;
  total_nodes: number;
  message: string;
  meta: NodeCatalogMeta;
}

export interface LatencyResult {
  avg_ms: number | null;
  min_ms: number | null;
  max_ms: number | null;
  jitter_ms: number | null;
  sent: number;
  succeeded: number;
  failed: number;
  tcp_fail_rate_pct: number;
  icmp_loss_pct: number | null;
  probe_method: 'tcp_connect' | 'http_rtt' | 'icmp_ping';
  samples_ms: number[];
}

export interface UserGeoInfo {
  ip: string;
  province: string;
  city: string;
  isp: string;
  raw_isp: string;
  source: string;
}

export interface AutoSelectResult {
  geo: UserGeoInfo;
  best_node: NodeItem | null;
  best_latency_ms: number | null;
  candidates: NodeItem[];
  probes: BatchNodeResult[];
}

export interface SpeedSample {
  phase: SpeedPhase;
  elapsed_secs: number;
  instant_mbps: number;
  avg_mbps: number;
  bytes: number;
  is_warmup: boolean;
}

export interface SpeedTestProgress {
  task_id: string;
  node: NodeItem;
  phase: SpeedPhase;
  progress_pct: number;
  current_mbps: number;
  download_avg_mbps: number;
  download_peak_mbps: number;
  upload_avg_mbps: number;
  upload_peak_mbps: number;
  latency: LatencyResult | null;
  sample: SpeedSample | null;
  bytes_downloaded: number;
  bytes_uploaded: number;
  message: string | null;
}

export interface SpeedTestResult {
  id: string;
  created_at: string;
  node: NodeItem;
  mode: TestMode;
  download_avg_mbps: number;
  download_peak_mbps: number;
  upload_avg_mbps: number;
  upload_peak_mbps: number;
  latency: LatencyResult;
  duration_secs: number;
  bytes_downloaded: number;
  bytes_uploaded: number;
  total_bytes: number;
  samples: SpeedSample[];
  executor_label: string;
  status: string;
}

export interface BatchNodeResult {
  node_id: string;
  status: BatchNodeStatus;
  latency_ms: number | null;
  error: string | null;
}

export interface BatchLatencyProgress {
  task_id: string;
  total: number;
  completed: number;
  available: number;
  timeout_count: number;
  failed_count: number;
  cancelled_count: number;
  remaining: number;
  latest: BatchNodeResult | null;
  finished: boolean;
  was_cancelled: boolean;
  elapsed_ms: number;
}

export interface SpeedTaskState {
  task_id: string;
  running: boolean;
  node: NodeItem;
  phase: SpeedPhase;
  progress_pct: number;
  current_mbps: number;
  download_avg_mbps: number;
  download_peak_mbps: number;
  upload_avg_mbps: number;
  upload_peak_mbps: number;
  latency: LatencyResult | null;
  bytes_downloaded: number;
  bytes_uploaded: number;
  samples: SpeedSample[];
  result: SpeedTestResult | null;
  error: string | null;
}

export interface BatchTaskState {
  task_id: string;
  running: boolean;
  total: number;
  completed: number;
  available: number;
  timeout_count: number;
  failed_count: number;
  cancelled_count: number;
  remaining: number;
  was_cancelled: boolean;
  elapsed_ms: number;
  results: Record<string, BatchNodeResult>;
}

export interface TaskSnapshot {
  speed_test: SpeedTaskState | null;
  batch_latency: BatchTaskState | null;
}

export type RealtimeEvent =
  | { type: 'speed_test_progress'; payload: SpeedTestProgress }
  | { type: 'speed_test_completed'; payload: SpeedTestResult }
  | { type: 'speed_test_error'; payload: { task_id: string; message: string } }
  | { type: 'batch_latency_progress'; payload: BatchLatencyProgress }
  | { type: 'snapshot'; payload: TaskSnapshot };

export interface SpeedTestConfig {
  download_threads: number;
  upload_threads: number;
  duration_secs: number;
  warmup_secs: number;
  connect_timeout_secs: number;
  latency_count: number;
  batch_concurrency: number;
  mode: TestMode;
  bandwidth_hint_mbps: number;
  max_traffic_mb: number | null;
}

export interface AppSettings {
  theme: ThemeMode;
  speed_unit: SpeedUnit;
  locale: string;
  auto_refresh_nodes: boolean;
  node_refresh_interval_hours: number;
  hide_ip_in_export: boolean;
  device_id: string;
  test_config: SpeedTestConfig;
}

export interface SystemInfo {
  app_name: string;
  version: string;
  runtime_mode: 'desktop' | 'web';
  executor_label: string;
  repo_url: string;
  node_source_url: string;
}

export interface AuthStatus {
  needs_setup: boolean;
  authenticated: boolean;
  username: string | null;
  csrf_token: string | null;
}

export interface UpdateCheckResult {
  current_version: string;
  latest_version: string | null;
  has_update: boolean;
  release_url: string;
  asset_name?: string | null;
  can_auto_update?: boolean;
  message: string;
}

export interface UpdateProgressEvent {
  stage: 'preparing' | 'downloading' | 'verifying' | 'installing' | 'restarting';
  pct: number;
  downloaded_bytes: number;
  total_bytes: number;
  message: string;
}
