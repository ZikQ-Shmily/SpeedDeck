use crate::batch::{run_batch_latency, BatchLatencyProgress, BatchNodeResult};
use crate::config::SpeedTestConfig;
use crate::engine::{run_speedtest, SpeedPhase, SpeedSample, SpeedTestProgress, SpeedTestResult};
use crate::error::{Result, SpeedDeckError};
use crate::latency::LatencyResult;
use crate::nodes::Node;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, RwLock};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum RealtimeEvent {
    SpeedTestProgress(Box<SpeedTestProgress>),
    SpeedTestCompleted(Box<SpeedTestResult>),
    SpeedTestError { task_id: String, message: String },
    BatchLatencyProgress(Box<BatchLatencyProgress>),
    Snapshot(Box<TaskSnapshot>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeedTaskState {
    pub task_id: String,
    pub running: bool,
    pub node: Node,
    pub phase: SpeedPhase,
    pub progress_pct: f64,
    pub current_mbps: f64,
    pub download_avg_mbps: f64,
    pub download_peak_mbps: f64,
    pub upload_avg_mbps: f64,
    pub upload_peak_mbps: f64,
    pub latency: Option<LatencyResult>,
    pub bytes_downloaded: u64,
    pub bytes_uploaded: u64,
    pub samples: Vec<SpeedSample>,
    pub result: Option<SpeedTestResult>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchTaskState {
    pub task_id: String,
    pub running: bool,
    pub total: usize,
    pub completed: usize,
    pub available: usize,
    pub timeout_count: usize,
    pub failed_count: usize,
    pub cancelled_count: usize,
    pub remaining: usize,
    pub was_cancelled: bool,
    pub elapsed_ms: u64,
    pub results: HashMap<String, BatchNodeResult>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TaskSnapshot {
    pub speed_test: Option<SpeedTaskState>,
    pub batch_latency: Option<BatchTaskState>,
}

struct ActiveHandle {
    task_id: String,
    cancel: CancellationToken,
}

/// Shared concurrent task coordinator for both Tauri Desktop and Axum Web server.
///
/// Guarantees:
/// - Prevents duplicate simultaneous speedtest or batch latency runs.
/// - Guards task state with unique `task_id` so cancelled older tasks never pollute newer tasks.
/// - Keeps full state snapshot in memory so page switches, browser refreshes, and WS reconnects
///   seamlessly resume observing active or completed tasks.
pub struct TaskManager {
    speed_state: Arc<RwLock<Option<SpeedTaskState>>>,
    speed_active: Arc<RwLock<Option<ActiveHandle>>>,
    batch_state: Arc<RwLock<Option<BatchTaskState>>>,
    batch_active: Arc<RwLock<Option<ActiveHandle>>>,
    tx: broadcast::Sender<RealtimeEvent>,
    allow_local: bool,
}

impl Default for TaskManager {
    fn default() -> Self {
        Self::new(false)
    }
}

impl TaskManager {
    pub fn new(allow_local: bool) -> Self {
        let (tx, _) = broadcast::channel(512);
        Self {
            speed_state: Arc::new(RwLock::new(None)),
            speed_active: Arc::new(RwLock::new(None)),
            batch_state: Arc::new(RwLock::new(None)),
            batch_active: Arc::new(RwLock::new(None)),
            tx,
            allow_local,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<RealtimeEvent> {
        self.tx.subscribe()
    }

    pub async fn snapshot(&self) -> TaskSnapshot {
        TaskSnapshot {
            speed_test: self.speed_state.read().await.clone(),
            batch_latency: self.batch_state.read().await.clone(),
        }
    }

    /// Start a single-node speed test in the background.
    /// `on_complete` is called with the final `SpeedTestResult` (e.g. for persisting to SQLite).
    pub async fn start_speedtest<F>(
        &self,
        node: Node,
        config: SpeedTestConfig,
        device_id: String,
        executor_label: String,
        on_complete: F,
    ) -> Result<String>
    where
        F: Fn(SpeedTestResult) + Send + Sync + 'static,
    {
        config.validate()?;

        let task_id = Uuid::new_v4().to_string();
        let cancel = CancellationToken::new();

        {
            let mut active = self.speed_active.write().await;
            if let Some(ref cur) = *active {
                return Err(SpeedDeckError::TaskAlreadyRunning(cur.task_id.clone()));
            }
            *active = Some(ActiveHandle {
                task_id: task_id.clone(),
                cancel: cancel.clone(),
            });
        }

        {
            let mut st = self.speed_state.write().await;
            *st = Some(SpeedTaskState {
                task_id: task_id.clone(),
                running: true,
                node: node.clone(),
                phase: SpeedPhase::Preparing,
                progress_pct: 0.0,
                current_mbps: 0.0,
                download_avg_mbps: 0.0,
                download_peak_mbps: 0.0,
                upload_avg_mbps: 0.0,
                upload_peak_mbps: 0.0,
                latency: None,
                bytes_downloaded: 0,
                bytes_uploaded: 0,
                samples: Vec::new(),
                result: None,
                error: None,
            });
        }

        let speed_state = self.speed_state.clone();
        let speed_active = self.speed_active.clone();
        let tx = self.tx.clone();
        let allow_local = self.allow_local;
        let tid = task_id.clone();

        tokio::spawn(async move {
            let state_for_cb = speed_state.clone();
            let tx_for_cb = tx.clone();
            let tid_for_cb = tid.clone();

            let res = run_speedtest(
                tid.clone(),
                node,
                config,
                device_id,
                executor_label,
                cancel,
                allow_local,
                move |progress| {
                    let _ = tx_for_cb
                        .send(RealtimeEvent::SpeedTestProgress(Box::new(progress.clone())));
                    let state_c = state_for_cb.clone();
                    let tid_c = tid_for_cb.clone();
                    tokio::spawn(async move {
                        let mut guard = state_c.write().await;
                        if let Some(ref mut cur) = *guard {
                            if cur.task_id == tid_c {
                                cur.phase = progress.phase;
                                cur.progress_pct = progress.progress_pct;
                                cur.current_mbps = progress.current_mbps;
                                cur.download_avg_mbps = progress.download_avg_mbps;
                                cur.download_peak_mbps = progress.download_peak_mbps;
                                cur.upload_avg_mbps = progress.upload_avg_mbps;
                                cur.upload_peak_mbps = progress.upload_peak_mbps;
                                if progress.latency.is_some() {
                                    cur.latency = progress.latency;
                                }
                                cur.bytes_downloaded = progress.bytes_downloaded;
                                cur.bytes_uploaded = progress.bytes_uploaded;
                                if let Some(s) = progress.sample {
                                    cur.samples.push(s);
                                }
                            }
                        }
                    });
                },
            )
            .await;

            match res {
                Ok(result) => {
                    on_complete(result.clone());
                    let mut guard = speed_state.write().await;
                    if let Some(ref mut cur) = *guard {
                        if cur.task_id == tid {
                            cur.running = false;
                            cur.phase = SpeedPhase::Completed;
                            cur.progress_pct = 100.0;
                            cur.current_mbps = 0.0;
                            cur.download_avg_mbps = result.download_avg_mbps;
                            cur.download_peak_mbps = result.download_peak_mbps;
                            cur.upload_avg_mbps = result.upload_avg_mbps;
                            cur.upload_peak_mbps = result.upload_peak_mbps;
                            cur.latency = Some(result.latency.clone());
                            cur.bytes_downloaded = result.bytes_downloaded;
                            cur.bytes_uploaded = result.bytes_uploaded;
                            cur.samples = result.samples.clone();
                            cur.result = Some(result.clone());
                            cur.error = None;
                        }
                    }
                    let _ = tx.send(RealtimeEvent::SpeedTestCompleted(Box::new(result)));
                }
                Err(err) => {
                    let is_cancelled = matches!(err, SpeedDeckError::Cancelled);
                    let err_msg = err.to_string();
                    {
                        let mut guard = speed_state.write().await;
                        if let Some(ref mut cur) = *guard {
                            if cur.task_id == tid {
                                cur.running = false;
                                cur.phase = if is_cancelled {
                                    SpeedPhase::Cancelled
                                } else {
                                    SpeedPhase::Failed
                                };
                                cur.current_mbps = 0.0;
                                cur.error = Some(err_msg.clone());
                            }
                        }
                    }
                    let _ = tx.send(RealtimeEvent::SpeedTestError {
                        task_id: tid.clone(),
                        message: err_msg,
                    });
                }
            }

            let mut active = speed_active.write().await;
            if active.as_ref().is_some_and(|a| a.task_id == tid) {
                *active = None;
            }
        });

        Ok(task_id)
    }

    pub async fn stop_speedtest(&self) -> bool {
        let active = self.speed_active.read().await;
        if let Some(ref handle) = *active {
            handle.cancel.cancel();
            return true;
        }
        false
    }

    /// Start a batch latency test over any number of nodes (NO arbitrary cap).
    pub async fn start_batch_latency(
        &self,
        nodes: Vec<Node>,
        concurrency: usize,
        timeout: Duration,
    ) -> Result<String> {
        let task_id = Uuid::new_v4().to_string();
        let cancel = CancellationToken::new();

        {
            let mut active = self.batch_active.write().await;
            if let Some(ref cur) = *active {
                return Err(SpeedDeckError::TaskAlreadyRunning(cur.task_id.clone()));
            }
            *active = Some(ActiveHandle {
                task_id: task_id.clone(),
                cancel: cancel.clone(),
            });
        }

        let total = nodes.len();
        {
            let mut st = self.batch_state.write().await;
            // Preserve previously measured results for nodes NOT in this new batch?
            // Keep existing map for untouched nodes and clear entries for nodes about to be probed.
            let mut prev_results = st.as_ref().map(|s| s.results.clone()).unwrap_or_default();
            for n in &nodes {
                prev_results.remove(&n.id);
            }
            *st = Some(BatchTaskState {
                task_id: task_id.clone(),
                running: true,
                total,
                completed: 0,
                available: 0,
                timeout_count: 0,
                failed_count: 0,
                cancelled_count: 0,
                remaining: total,
                was_cancelled: false,
                elapsed_ms: 0,
                results: prev_results,
            });
        }

        let batch_state = self.batch_state.clone();
        let batch_active = self.batch_active.clone();
        let tx = self.tx.clone();
        let allow_local = self.allow_local;
        let tid = task_id.clone();

        tokio::spawn(async move {
            let state_for_cb = batch_state.clone();
            let tx_for_cb = tx.clone();
            let tid_for_cb = tid.clone();

            let summary = run_batch_latency(
                tid.clone(),
                nodes,
                concurrency,
                timeout,
                cancel,
                allow_local,
                move |progress| {
                    let _ = tx_for_cb.send(RealtimeEvent::BatchLatencyProgress(Box::new(
                        progress.clone(),
                    )));
                    let state_c = state_for_cb.clone();
                    let tid_c = tid_for_cb.clone();
                    tokio::spawn(async move {
                        let mut guard = state_c.write().await;
                        if let Some(ref mut cur) = *guard {
                            if cur.task_id == tid_c {
                                cur.completed = progress.completed;
                                cur.available = progress.available;
                                cur.timeout_count = progress.timeout_count;
                                cur.failed_count = progress.failed_count;
                                cur.cancelled_count = progress.cancelled_count;
                                cur.remaining = progress.remaining;
                                cur.was_cancelled = progress.was_cancelled;
                                cur.elapsed_ms = progress.elapsed_ms;
                                if let Some(latest) = progress.latest {
                                    cur.results.insert(latest.node_id.clone(), latest);
                                }
                            }
                        }
                    });
                },
            )
            .await;

            {
                let mut guard = batch_state.write().await;
                if let Some(ref mut cur) = *guard {
                    if cur.task_id == tid {
                        cur.running = false;
                        cur.completed = summary.completed;
                        cur.available = summary.available;
                        cur.timeout_count = summary.timeout_count;
                        cur.failed_count = summary.failed_count;
                        cur.cancelled_count = summary.cancelled_count;
                        cur.remaining = summary.total.saturating_sub(summary.completed);
                        cur.was_cancelled = summary.was_cancelled;
                        cur.elapsed_ms = summary.elapsed_ms;
                        for (k, v) in summary.results {
                            cur.results.insert(k, v);
                        }
                    }
                }
            }

            let mut active = batch_active.write().await;
            if active.as_ref().is_some_and(|a| a.task_id == tid) {
                *active = None;
            }
        });

        Ok(task_id)
    }

    pub async fn stop_batch_latency(&self) -> bool {
        let active = self.batch_active.read().await;
        if let Some(ref handle) = *active {
            handle.cancel.cancel();
            return true;
        }
        false
    }
}
