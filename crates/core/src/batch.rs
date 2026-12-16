use crate::latency::{probe_tcp_once, ProbeFailure};
use crate::nodes::Node;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchNodeStatus {
    Ok,
    Timeout,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchNodeResult {
    pub node_id: String,
    pub status: BatchNodeStatus,
    pub latency_ms: Option<f64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchLatencyProgress {
    pub task_id: String,
    pub total: usize,
    pub completed: usize,
    pub available: usize,
    pub timeout_count: usize,
    pub failed_count: usize,
    pub cancelled_count: usize,
    pub remaining: usize,
    pub latest: Option<BatchNodeResult>,
    pub finished: bool,
    pub was_cancelled: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchLatencySummary {
    pub task_id: String,
    pub total: usize,
    pub completed: usize,
    pub available: usize,
    pub timeout_count: usize,
    pub failed_count: usize,
    pub cancelled_count: usize,
    pub was_cancelled: bool,
    pub elapsed_ms: u64,
    pub results: HashMap<String, BatchNodeResult>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LatencySortOrder {
    None,
    Asc,
    Desc,
}

/// Execute batch TCP latency probing over an arbitrary list of validated nodes.
///
/// Design guarantees:
/// - **Full-list processing**: every supplied node enters the work queue.
/// - **Bounded concurrency** via `Semaphore` decoupled from total node count.
/// - **Bounded in-flight tasks**: acquires semaphore permit *before* spawning each worker so
///   large node sets maintain small, steady memory overhead.
/// - **True cancellation**: `CancellationToken` cancels both queued work and in-flight probes.
pub async fn run_batch_latency<F>(
    task_id: String,
    nodes: Vec<Node>,
    concurrency: usize,
    timeout: Duration,
    cancel: CancellationToken,
    allow_local: bool,
    on_progress: F,
) -> BatchLatencySummary
where
    F: Fn(BatchLatencyProgress) + Send + Sync + 'static,
{
    let total = nodes.len();
    let started = Instant::now();
    let on_progress = Arc::new(on_progress);

    on_progress(BatchLatencyProgress {
        task_id: task_id.clone(),
        total,
        completed: 0,
        available: 0,
        timeout_count: 0,
        failed_count: 0,
        cancelled_count: 0,
        remaining: total,
        latest: None,
        finished: total == 0,
        was_cancelled: false,
        elapsed_ms: 0,
    });

    if total == 0 {
        return BatchLatencySummary {
            task_id,
            total: 0,
            completed: 0,
            available: 0,
            timeout_count: 0,
            failed_count: 0,
            cancelled_count: 0,
            was_cancelled: false,
            elapsed_ms: 0,
            results: HashMap::new(),
        };
    }

    let workers_limit = concurrency.clamp(1, 128);
    let semaphore = Arc::new(Semaphore::new(workers_limit));

    let completed = Arc::new(AtomicUsize::new(0));
    let available = Arc::new(AtomicUsize::new(0));
    let timeout_count = Arc::new(AtomicUsize::new(0));
    let failed_count = Arc::new(AtomicUsize::new(0));
    let cancelled_count = Arc::new(AtomicUsize::new(0));

    let mut join_set: JoinSet<BatchNodeResult> = JoinSet::new();
    let mut results = HashMap::with_capacity(total);
    let mut iter = nodes.into_iter();
    let mut stopped_early = false;

    for node in iter.by_ref() {
        let permit = tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                stopped_early = true;
                // Record this node as cancelled too
                let c_cnt = cancelled_count.fetch_add(1, AtomicOrdering::Relaxed) + 1;
                let done = completed.fetch_add(1, AtomicOrdering::Relaxed) + 1;
                let res = BatchNodeResult {
                    node_id: node.id.clone(),
                    status: BatchNodeStatus::Cancelled,
                    latency_ms: None,
                    error: Some("任务已停止".into()),
                };
                results.insert(node.id.clone(), res.clone());
                on_progress(BatchLatencyProgress {
                    task_id: task_id.clone(),
                    total,
                    completed: done,
                    available: available.load(AtomicOrdering::Relaxed),
                    timeout_count: timeout_count.load(AtomicOrdering::Relaxed),
                    failed_count: failed_count.load(AtomicOrdering::Relaxed),
                    cancelled_count: c_cnt,
                    remaining: total.saturating_sub(done),
                    latest: Some(res),
                    finished: false,
                    was_cancelled: true,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                });
                break;
            }
            p = semaphore.clone().acquire_owned() => {
                match p {
                    Ok(permit) => permit,
                    Err(_) => break,
                }
            }
        };

        // Drain any already-finished tasks without blocking so `JoinSet` stays bounded
        while let Some(joined) = join_set.try_join_next() {
            if let Ok(res) = joined {
                results.insert(res.node_id.clone(), res);
            }
        }

        let task_id_c = task_id.clone();
        let cancel_c = cancel.clone();
        let completed_c = completed.clone();
        let available_c = available.clone();
        let timeout_c = timeout_count.clone();
        let failed_c = failed_count.clone();
        let cancelled_c = cancelled_count.clone();
        let on_progress_c = on_progress.clone();

        join_set.spawn(async move {
            let _permit = permit;
            let probe = probe_tcp_once(&node.ip, node.port, timeout, &cancel_c, allow_local).await;

            let (status, latency_ms, error) = match probe {
                Ok(rtt) => {
                    available_c.fetch_add(1, AtomicOrdering::Relaxed);
                    (BatchNodeStatus::Ok, Some(rtt), None)
                }
                Err(ProbeFailure::Timeout) => {
                    timeout_c.fetch_add(1, AtomicOrdering::Relaxed);
                    (
                        BatchNodeStatus::Timeout,
                        None,
                        Some(ProbeFailure::Timeout.as_message().to_string()),
                    )
                }
                Err(ProbeFailure::Cancelled) => {
                    cancelled_c.fetch_add(1, AtomicOrdering::Relaxed);
                    (
                        BatchNodeStatus::Cancelled,
                        None,
                        Some(ProbeFailure::Cancelled.as_message().to_string()),
                    )
                }
                Err(other) => {
                    failed_c.fetch_add(1, AtomicOrdering::Relaxed);
                    (
                        BatchNodeStatus::Failed,
                        None,
                        Some(other.as_message().to_string()),
                    )
                }
            };

            let done = completed_c.fetch_add(1, AtomicOrdering::Relaxed) + 1;
            let res = BatchNodeResult {
                node_id: node.id,
                status,
                latency_ms,
                error,
            };

            on_progress_c(BatchLatencyProgress {
                task_id: task_id_c,
                total,
                completed: done,
                available: available_c.load(AtomicOrdering::Relaxed),
                timeout_count: timeout_c.load(AtomicOrdering::Relaxed),
                failed_count: failed_c.load(AtomicOrdering::Relaxed),
                cancelled_count: cancelled_c.load(AtomicOrdering::Relaxed),
                remaining: total.saturating_sub(done),
                latest: Some(res.clone()),
                finished: false,
                was_cancelled: cancel_c.is_cancelled(),
                elapsed_ms: started.elapsed().as_millis() as u64,
            });

            res
        });
    }

    // Wait for all spawned in-flight tasks to finish (they exit rapidly on cancel)
    while let Some(joined) = join_set.join_next().await {
        if let Ok(res) = joined {
            results.insert(res.node_id.clone(), res);
        }
    }

    // Mark remaining unstarted nodes as cancelled if stopped early
    if stopped_early {
        for rem_node in iter {
            cancelled_count.fetch_add(1, AtomicOrdering::Relaxed);
            results.insert(
                rem_node.id.clone(),
                BatchNodeResult {
                    node_id: rem_node.id,
                    status: BatchNodeStatus::Cancelled,
                    latency_ms: None,
                    error: Some("任务已停止".into()),
                },
            );
        }
    }

    let final_completed = completed.load(AtomicOrdering::Relaxed);
    let final_available = available.load(AtomicOrdering::Relaxed);
    let final_timeout = timeout_count.load(AtomicOrdering::Relaxed);
    let final_failed = failed_count.load(AtomicOrdering::Relaxed);
    let final_cancelled = cancelled_count.load(AtomicOrdering::Relaxed);
    let was_cancelled = cancel.is_cancelled();
    let elapsed_ms = started.elapsed().as_millis() as u64;

    on_progress(BatchLatencyProgress {
        task_id: task_id.clone(),
        total,
        completed: final_completed,
        available: final_available,
        timeout_count: final_timeout,
        failed_count: final_failed,
        cancelled_count: final_cancelled,
        remaining: total.saturating_sub(final_completed),
        latest: None,
        finished: true,
        was_cancelled,
        elapsed_ms,
    });

    BatchLatencySummary {
        task_id,
        total,
        completed: final_completed,
        available: final_available,
        timeout_count: final_timeout,
        failed_count: final_failed,
        cancelled_count: final_cancelled,
        was_cancelled,
        elapsed_ms,
        results,
    }
}

/// Sort nodes by measured latency while always pinning untested, timed-out,
/// failed, and cancelled nodes at the end regardless of ascending/descending order.
pub fn sort_nodes_by_latency(
    nodes: &mut [Node],
    results: &HashMap<String, BatchNodeResult>,
    order: LatencySortOrder,
) {
    if order == LatencySortOrder::None {
        return;
    }

    let valid_latency = |id: &str| -> Option<f64> {
        results.get(id).and_then(|r| {
            if r.status == BatchNodeStatus::Ok {
                r.latency_ms
            } else {
                None
            }
        })
    };

    nodes.sort_by(|a, b| match (valid_latency(&a.id), valid_latency(&b.id)) {
        (Some(la), Some(lb)) => {
            let cmp = la.partial_cmp(&lb).unwrap_or(Ordering::Equal);
            match order {
                LatencySortOrder::Asc => cmp,
                LatencySortOrder::Desc => cmp.reverse(),
                LatencySortOrder::None => Ordering::Equal,
            }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.name.cmp(&b.name),
    });
}
