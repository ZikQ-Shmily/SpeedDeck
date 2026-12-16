use chrono::Local;
use clap::Parser;
use console::{style, Term};
use indicatif::{ProgressBar, ProgressStyle};
use serde::Serialize;
use speeddeck_core::{
    format_bytes, run_batch_latency, run_speedtest, sort_nodes_by_latency, BatchNodeStatus,
    LatencySortOrder, Node, NodeFilter, NodeManager, NodeSourceMode, SpeedDeckError, SpeedPhase,
    SpeedTestConfig, SpeedTestResult, SpeedUnit, TestMode, APP_CN_NAME, APP_NAME, APP_VERSION,
};
use speeddeck_storage::{HistoryQuery, Storage};
use std::collections::BTreeSet;
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Parser, Debug)]
#[command(
    name = "speeddeck",
    version = APP_VERSION,
    about = "SpeedDeck (测速台) — 轻量、开源、跨平台网络测速命令行工具",
    long_about = "SpeedDeck (测速台) 跨平台网络测速工具。\n不传任何筛选或动作参数时将进入交互式菜单；传参时支持自动化测速、批量测延迟与 JSON 输出。"
)]
struct Cli {
    /// 列出匹配的测速节点
    #[arg(long)]
    list: bool,

    /// 按省份筛选节点（例如：广东、北京、上海）
    #[arg(long)]
    province: Option<String>,

    /// 按城市筛选节点（例如：广州、深圳、杭州）
    #[arg(long)]
    city: Option<String>,

    /// 按运营商筛选节点（例如：电信、联通、移动）
    #[arg(long, alias = "operator")]
    isp: Option<String>,

    /// 按节点名称关键词筛选（例如：广州联通）
    #[arg(long)]
    name: Option<String>,

    /// 同时设置下载和上传并发线程数 (1-32)
    #[arg(long)]
    threads: Option<usize>,

    /// 下载并发线程数 (1-32)
    #[arg(long)]
    download_threads: Option<usize>,

    /// 上传并发线程数 (1-32)
    #[arg(long)]
    upload_threads: Option<usize>,

    /// 测速持续时间（秒，默认 8）
    #[arg(long)]
    duration: Option<u64>,

    /// 预热时间（秒，默认 2）
    #[arg(long)]
    warmup: Option<u64>,

    /// 连接超时时间（秒，默认 5）
    #[arg(long)]
    timeout: Option<u64>,

    /// 单节点延迟探测次数（默认 6）
    #[arg(long)]
    latency_count: Option<u32>,

    /// 批量测延迟并发数（默认 32）
    #[arg(long)]
    concurrency: Option<usize>,

    /// 对匹配节点执行批量 TCP 延迟测试
    #[arg(long)]
    latency: bool,

    /// 仅执行下载测速
    #[arg(long, conflicts_with = "upload_only")]
    download_only: bool,

    /// 仅执行上传测速
    #[arg(long, conflicts_with = "download_only")]
    upload_only: bool,

    /// 以合法 JSON 格式输出到标准输出（日志与进度输出到标准错误）
    #[arg(long)]
    json: bool,

    /// 禁用终端彩色输出
    #[arg(long)]
    no_color: bool,

    /// 速率显示单位 (mbps | gbps | mb/s | gb/s)
    #[arg(long, default_value = "mbps")]
    unit: SpeedUnit,

    /// 立即从官方指定节点源刷新节点库
    #[arg(long)]
    refresh: bool,

    /// 查看本地历史测速记录
    #[arg(long)]
    history: bool,

    /// 历史记录显示条数
    #[arg(long, default_value_t = 20)]
    history_limit: usize,

    /// 自定义本地数据目录（缓存与 SQLite 历史数据库）
    #[arg(long, env = "SPEEDDECK_DATA_DIR")]
    data_dir: Option<PathBuf>,
}

impl Cli {
    fn has_direct_action(&self) -> bool {
        self.list
            || self.province.is_some()
            || self.city.is_some()
            || self.isp.is_some()
            || self.name.is_some()
            || self.latency
            || self.download_only
            || self.upload_only
            || self.refresh
            || self.history
            || self.json
    }
}

fn default_data_dir() -> PathBuf {
    if let Some(dir) = dirs::data_local_dir() {
        dir.join("SpeedDeck")
    } else if let Some(home) = dirs::home_dir() {
        home.join(".speeddeck")
    } else {
        PathBuf::from(".speeddeck")
    }
}

fn build_config(cli: &Cli, base: &SpeedTestConfig) -> SpeedTestConfig {
    let mut cfg = base.clone();
    if let Some(t) = cli.threads {
        cfg.download_threads = t;
        cfg.upload_threads = t;
    }
    if let Some(dt) = cli.download_threads {
        cfg.download_threads = dt;
    }
    if let Some(ut) = cli.upload_threads {
        cfg.upload_threads = ut;
    }
    if let Some(d) = cli.duration {
        cfg.duration_secs = d;
    }
    if let Some(w) = cli.warmup {
        cfg.warmup_secs = w;
    }
    if let Some(t) = cli.timeout {
        cfg.connect_timeout_secs = t;
    }
    if let Some(lc) = cli.latency_count {
        cfg.latency_count = lc;
    }
    if let Some(c) = cli.concurrency {
        cfg.batch_concurrency = c;
    }
    cfg.mode = if cli.download_only {
        TestMode::DownloadOnly
    } else if cli.upload_only {
        TestMode::UploadOnly
    } else {
        TestMode::Full
    };
    cfg.clamped()
}

fn setup_color(cli: &Cli) {
    if cli.no_color
        || cli.json
        || std::env::var_os("NO_COLOR").is_some()
        || !io::stdout().is_terminal()
    {
        console::set_colors_enabled(false);
        console::set_colors_enabled_stderr(false);
    }
}

fn log_info(json_mode: bool, msg: &str) {
    if json_mode {
        eprintln!("[SpeedDeck] {msg}");
    } else {
        println!("{} {}", style("▸").cyan().bold(), msg);
    }
}

fn log_warn(msg: &str) {
    eprintln!("{} {}", style("[!]").yellow().bold(), msg);
}

fn log_err(msg: &str) {
    eprintln!("{} {}", style("[错误]").red().bold(), msg);
}

fn executor_label() -> String {
    let host = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "local-cli".to_string());
    format!("CLI ({host})")
}

#[derive(Serialize)]
struct JsonError<'a> {
    ok: bool,
    error: &'a str,
}

fn emit_json<T: Serialize>(val: &T) {
    if let Ok(s) = serde_json::to_string_pretty(val) {
        println!("{s}");
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    setup_color(&cli);

    let data_dir = cli.data_dir.clone().unwrap_or_else(default_data_dir);
    let node_manager = match NodeManager::new(&data_dir) {
        Ok(m) => Arc::new(m),
        Err(e) => {
            if cli.json {
                emit_json(&JsonError {
                    ok: false,
                    error: &e.to_string(),
                });
            } else {
                log_err(&format!("初始化节点库失败: {e}"));
            }
            return ExitCode::from(1);
        }
    };

    let storage = match Storage::open(data_dir.join("speeddeck.db")) {
        Ok(s) => s,
        Err(e) => {
            if cli.json {
                emit_json(&JsonError {
                    ok: false,
                    error: &e.to_string(),
                });
            } else {
                log_err(&format!("初始化本地数据库失败: {e}"));
            }
            return ExitCode::from(1);
        }
    };

    let settings = storage.load_settings().unwrap_or_default();
    let cancel = CancellationToken::new();

    // Handle Ctrl+C gracefully
    {
        let cancel_sig = cancel.clone();
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                cancel_sig.cancel();
            }
        });
    }

    // Background non-blocking refresh when due (skip if user explicitly requested --refresh)
    if !cli.refresh
        && settings.auto_refresh_nodes
        && node_manager
            .is_refresh_due(settings.node_refresh_interval_hours)
            .await
    {
        let nm_bg = node_manager.clone();
        tokio::spawn(async move {
            let _ = nm_bg.refresh(false).await;
        });
    }

    if cli.refresh {
        log_info(cli.json, "正在从官方指定节点源检查更新...");
        match node_manager.refresh(true).await {
            Ok(outcome) => {
                if cli.json
                    && !cli.list
                    && !cli.latency
                    && !cli.history
                    && cli.province.is_none()
                    && cli.city.is_none()
                    && cli.isp.is_none()
                    && cli.name.is_none()
                {
                    emit_json(&outcome);
                    return ExitCode::SUCCESS;
                }
                log_info(cli.json, &outcome.message);
                if !cli.list
                    && !cli.latency
                    && !cli.history
                    && cli.province.is_none()
                    && cli.city.is_none()
                    && cli.isp.is_none()
                    && cli.name.is_none()
                    && !cli.download_only
                    && !cli.upload_only
                {
                    return ExitCode::SUCCESS;
                }
            }
            Err(e) => {
                if cli.json {
                    emit_json(&JsonError {
                        ok: false,
                        error: &e.to_string(),
                    });
                } else {
                    log_err(&e.to_string());
                }
                return ExitCode::from(1);
            }
        }
    }

    if cli.history {
        let query = HistoryQuery {
            limit: Some(cli.history_limit),
            ..Default::default()
        };
        return match storage.list_history(&query) {
            Ok(items) => {
                if cli.json {
                    emit_json(&items);
                } else {
                    print_history_table(&items, cli.unit);
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                if cli.json {
                    emit_json(&JsonError {
                        ok: false,
                        error: &e.to_string(),
                    });
                } else {
                    log_err(&format!("读取历史记录失败: {e}"));
                }
                ExitCode::from(1)
            }
        };
    }

    if !cli.has_direct_action() {
        return run_interactive_menu(&node_manager, &storage, &settings, cli.unit, &cancel).await;
    }

    let filter = NodeFilter {
        province: cli.province.clone(),
        city: cli.city.clone(),
        isp: cli.isp.clone(),
        keyword: cli.name.clone(),
        favorites_only: false,
    };

    let matched = node_manager.filter_nodes(&filter, None).await;
    if matched.is_empty() {
        let msg = "没有匹配筛选条件的测速节点";
        if cli.json {
            emit_json(&JsonError {
                ok: false,
                error: msg,
            });
        } else {
            log_warn(msg);
        }
        return ExitCode::from(2);
    }

    if cli.list {
        if cli.json {
            emit_json(&matched);
        } else {
            print_nodes_table(&matched, None);
        }
        return ExitCode::SUCCESS;
    }

    let cfg = build_config(&cli, &settings.test_config);

    if cli.latency {
        return exec_batch_latency(&matched, &cfg, cli.json, &cancel).await;
    }

    let no_user_filter =
        cli.province.is_none() && cli.city.is_none() && cli.isp.is_none() && cli.name.is_none();

    // Select single target node: auto geo+ISP optimal pick if no filter, else fastest in filtered set
    let target = if matched.len() == 1 {
        matched[0].clone()
    } else if no_user_filter {
        log_info(
            cli.json,
            "正在自动识别网络归属地与运营商并优选最低延迟节点...",
        );
        let auto = speeddeck_core::auto_select_best_node(&matched, None, cancel.clone()).await;
        if !auto.geo.province.is_empty() || !auto.geo.isp.is_empty() {
            log_info(
                cli.json,
                &format!(
                    "识别网络: {} {} {}",
                    auto.geo.province, auto.geo.city, auto.geo.isp
                ),
            );
        }
        match auto.best_node {
            Some(n) => n,
            None => {
                if cancel.is_cancelled() {
                    return ExitCode::from(130);
                }
                let msg = "未找到可用的测速节点";
                if cli.json {
                    emit_json(&JsonError {
                        ok: false,
                        error: msg,
                    });
                } else {
                    log_err(msg);
                }
                return ExitCode::from(1);
            }
        }
    } else {
        log_info(
            cli.json,
            &format!(
                "匹配到 {} 个节点，正在自动筛选延迟最低的可用节点...",
                matched.len()
            ),
        );
        match select_fastest_node(&matched, cfg.batch_concurrency, &cancel).await {
            Some(n) => n,
            None => {
                if cancel.is_cancelled() {
                    return ExitCode::from(130);
                }
                let msg = "所选节点均不可达或连接超时";
                if cli.json {
                    emit_json(&JsonError {
                        ok: false,
                        error: msg,
                    });
                } else {
                    log_err(msg);
                }
                return ExitCode::from(1);
            }
        }
    };

    exec_single_speedtest(
        target,
        cfg,
        &settings.device_id,
        &storage,
        cli.unit,
        cli.json,
        &cancel,
    )
    .await
}

async fn select_fastest_node(
    candidates: &[Node],
    concurrency: usize,
    cancel: &CancellationToken,
) -> Option<Node> {
    let summary = run_batch_latency(
        Uuid::new_v4().to_string(),
        candidates.to_vec(),
        concurrency.clamp(8, 64),
        Duration::from_millis(1800),
        cancel.clone(),
        false,
        |_| {},
    )
    .await;

    let mut ranked = candidates.to_vec();
    sort_nodes_by_latency(&mut ranked, &summary.results, LatencySortOrder::Asc);
    ranked.into_iter().find(|n| {
        summary
            .results
            .get(&n.id)
            .is_some_and(|r| r.status == BatchNodeStatus::Ok && r.latency_ms.is_some())
    })
}

async fn exec_batch_latency(
    nodes: &[Node],
    cfg: &SpeedTestConfig,
    json_mode: bool,
    cancel: &CancellationToken,
) -> ExitCode {
    let total = nodes.len();
    log_info(
        json_mode,
        &format!(
            "开始批量 TCP 延迟测试：共 {total} 个节点（并发 {}）",
            cfg.batch_concurrency
        ),
    );

    let pb = if !json_mode && io::stderr().is_terminal() {
        let bar = ProgressBar::new(total as u64);
        bar.set_style(
            ProgressStyle::with_template(
                "{spinner:.cyan} [{elapsed_precise}] [{bar:32.cyan/blue}] {pos}/{len} ({msg})",
            )
            .unwrap_or_else(|_| ProgressStyle::default_bar())
            .progress_chars("█▓░"),
        );
        Some(Arc::new(bar))
    } else {
        None
    };

    let pb_cb = pb.clone();
    let summary = run_batch_latency(
        Uuid::new_v4().to_string(),
        nodes.to_vec(),
        cfg.batch_concurrency,
        Duration::from_secs(cfg.connect_timeout_secs.min(3)),
        cancel.clone(),
        false,
        move |p| {
            if let Some(ref bar) = pb_cb {
                bar.set_position(p.completed as u64);
                bar.set_message(format!(
                    "可用 {} | 超时 {} | 失败 {} | 剩余 {}",
                    p.available, p.timeout_count, p.failed_count, p.remaining
                ));
            }
        },
    )
    .await;

    if let Some(bar) = pb {
        bar.finish_and_clear();
    }

    let mut sorted = nodes.to_vec();
    sort_nodes_by_latency(&mut sorted, &summary.results, LatencySortOrder::Asc);

    if json_mode {
        #[derive(Serialize)]
        struct BatchJsonOut {
            summary: speeddeck_core::BatchLatencySummary,
            nodes: Vec<Node>,
        }
        emit_json(&BatchJsonOut {
            summary: summary.clone(),
            nodes: sorted,
        });
    } else {
        println!();
        println!(
            "{}  {} / {}",
            style("测试进度").bold(),
            summary.completed,
            summary.total
        );
        println!(
            "{}  {}",
            style("可用节点").green().bold(),
            summary.available
        );
        println!(
            "{}  {}",
            style("超时节点").yellow().bold(),
            summary.timeout_count
        );
        println!(
            "{}  {}",
            style("失败节点").red().bold(),
            summary.failed_count
        );
        println!(
            "{}  {}",
            style("剩余节点").dim(),
            summary.total.saturating_sub(summary.completed)
        );
        println!();
        print_nodes_table(&sorted, Some(&summary.results));
    }

    if summary.was_cancelled {
        ExitCode::from(130)
    } else {
        ExitCode::SUCCESS
    }
}

async fn exec_single_speedtest(
    node: Node,
    cfg: SpeedTestConfig,
    device_id: &str,
    storage: &Storage,
    unit: SpeedUnit,
    json_mode: bool,
    cancel: &CancellationToken,
) -> ExitCode {
    log_info(
        json_mode,
        &format!(
            "目标节点: {} [{}/{}/{}] ({}:{})",
            node.name, node.province, node.city, node.isp, node.ip, node.port
        ),
    );

    let pb = if !json_mode && io::stderr().is_terminal() {
        let bar = ProgressBar::new(100);
        bar.set_style(
            ProgressStyle::with_template(
                "{spinner:.cyan} [{bar:30.cyan/blue}] {percent:>3}%  {msg}",
            )
            .unwrap_or_else(|_| ProgressStyle::default_bar())
            .progress_chars("█▓░"),
        );
        Some(Arc::new(bar))
    } else {
        None
    };

    let pb_cb = pb.clone();
    let res = run_speedtest(
        Uuid::new_v4().to_string(),
        node,
        cfg,
        device_id.to_string(),
        executor_label(),
        cancel.clone(),
        false,
        move |p| {
            if let Some(ref bar) = pb_cb {
                bar.set_position(p.progress_pct.clamp(0.0, 100.0) as u64);
                let stage = match p.phase {
                    SpeedPhase::Preparing => "准备中".to_string(),
                    SpeedPhase::Latency => "TCP 延迟探测".to_string(),
                    SpeedPhase::Download => {
                        format!("下载测速 {}", unit.format_mbps(p.current_mbps))
                    }
                    SpeedPhase::Upload => format!("上传测速 {}", unit.format_mbps(p.current_mbps)),
                    SpeedPhase::Completed => "测速完成".to_string(),
                    SpeedPhase::Cancelled => "已取消".to_string(),
                    SpeedPhase::Failed => "测速失败".to_string(),
                };
                bar.set_message(stage);
            }
        },
    )
    .await;

    if let Some(bar) = pb {
        bar.finish_and_clear();
    }

    match res {
        Ok(result) => {
            let _ = storage.insert_history(&result);
            if json_mode {
                emit_json(&result);
            } else {
                print_speedtest_result(&result, unit);
            }
            ExitCode::SUCCESS
        }
        Err(SpeedDeckError::Cancelled) => {
            if json_mode {
                emit_json(&JsonError {
                    ok: false,
                    error: "测速任务已取消",
                });
            } else {
                log_warn("测速任务已取消");
            }
            ExitCode::from(130)
        }
        Err(e) => {
            if json_mode {
                emit_json(&JsonError {
                    ok: false,
                    error: &e.to_string(),
                });
            } else {
                log_err(&format!("测速失败: {e}"));
            }
            ExitCode::from(1)
        }
    }
}

fn print_speedtest_result(r: &SpeedTestResult, unit: SpeedUnit) {
    let sep = style("─".repeat(64)).dim();
    println!();
    println!(
        "{}",
        style(format!("  {APP_NAME} ({APP_CN_NAME}) 测速报告"))
            .cyan()
            .bold()
    );
    println!("{sep}");
    println!(
        "  {:<12} {} ({} / {} / {})",
        style("测速节点").dim(),
        style(&r.node.name).bold(),
        r.node.province,
        r.node.city,
        r.node.isp
    );
    println!(
        "  {:<12} {}:{}",
        style("节点地址").dim(),
        r.node.ip,
        r.node.port
    );
    println!(
        "  {:<12} {}   (峰值 {})",
        style("下载速率").dim(),
        style(unit.format_mbps(r.download_avg_mbps)).green().bold(),
        unit.format_mbps(r.download_peak_mbps)
    );
    println!(
        "  {:<12} {}   (峰值 {})",
        style("上传速率").dim(),
        style(unit.format_mbps(r.upload_avg_mbps)).cyan().bold(),
        unit.format_mbps(r.upload_peak_mbps)
    );
    let lat_avg = r
        .latency
        .avg_ms
        .map(|v| format!("{v:.2} ms"))
        .unwrap_or_else(|| "-".into());
    let lat_range = match (r.latency.min_ms, r.latency.max_ms) {
        (Some(mn), Some(mx)) => format!("最小 {mn:.2} ms / 最大 {mx:.2} ms"),
        _ => "-".into(),
    };
    let jitter = r
        .latency
        .jitter_ms
        .map(|v| format!("{v:.2} ms"))
        .unwrap_or_else(|| "-".into());
    println!(
        "  {:<12} {}   ({})",
        style("TCP 延迟").dim(),
        style(lat_avg).yellow().bold(),
        lat_range
    );
    println!(
        "  {:<12} {}   |   TCP 连接失败率: {:.1}% ({}/{})",
        style("网络抖动").dim(),
        jitter,
        r.latency.tcp_fail_rate_pct,
        r.latency.failed,
        r.latency.sent
    );
    println!(
        "  {:<12} {:.2} s   |   消耗流量: {} (下行 {} / 上行 {})",
        style("测试耗时").dim(),
        r.duration_secs,
        format_bytes(r.total_bytes),
        format_bytes(r.bytes_downloaded),
        format_bytes(r.bytes_uploaded)
    );
    println!(
        "  {:<12} {}",
        style("完成时间").dim(),
        r.created_at
            .with_timezone(&Local)
            .format("%Y-%m-%d %H:%M:%S")
    );
    println!("{sep}");
    println!();
}

fn print_nodes_table(
    nodes: &[Node],
    latencies: Option<&std::collections::HashMap<String, speeddeck_core::BatchNodeResult>>,
) {
    println!(
        "{:<4} {:<16} {:<8} {:<12} {:<8} {:<22} {:<10}",
        style("#").dim(),
        style("节点名称").bold(),
        style("省份").bold(),
        style("城市").bold(),
        style("运营商").bold(),
        style("地址").bold(),
        style("TCP延迟").bold(),
    );
    println!("{}", style("─".repeat(86)).dim());

    for (idx, n) in nodes.iter().enumerate() {
        let lat_str = match latencies.and_then(|m| m.get(&n.id)) {
            Some(r) => match r.status {
                BatchNodeStatus::Ok => match r.latency_ms {
                    Some(ms) if ms < 40.0 => style(format!("{ms:.1} ms")).green().to_string(),
                    Some(ms) if ms < 100.0 => style(format!("{ms:.1} ms")).yellow().to_string(),
                    Some(ms) => style(format!("{ms:.1} ms")).red().to_string(),
                    None => "-".into(),
                },
                BatchNodeStatus::Timeout => style("超时").yellow().to_string(),
                BatchNodeStatus::Failed => style("失败").red().to_string(),
                BatchNodeStatus::Cancelled => style("已取消").dim().to_string(),
            },
            None => style("-").dim().to_string(),
        };
        println!(
            "{:<4} {:<16} {:<8} {:<12} {:<8} {:<22} {}",
            idx + 1,
            n.name,
            n.province,
            n.city,
            n.isp,
            n.addr_string(),
            lat_str
        );
    }
    println!("\n共显示 {} 个节点。", nodes.len());
}

fn print_history_table(items: &[SpeedTestResult], unit: SpeedUnit) {
    if items.is_empty() {
        println!("暂无本地历史测速记录。");
        return;
    }
    println!(
        "{:<19} {:<14} {:<14} {:<14} {:<10} {:<10}",
        style("时间").bold(),
        style("节点").bold(),
        style("下载").bold(),
        style("上传").bold(),
        style("延迟").bold(),
        style("流量").bold(),
    );
    println!("{}", style("─".repeat(88)).dim());
    for item in items {
        let t = item
            .created_at
            .with_timezone(&Local)
            .format("%Y-%m-%d %H:%M:%S");
        let lat = item
            .latency
            .avg_ms
            .map(|v| format!("{v:.1} ms"))
            .unwrap_or_else(|| "-".into());
        println!(
            "{:<19} {:<14} {:<14} {:<14} {:<10} {:<10}",
            t,
            item.node.name,
            unit.format_mbps(item.download_avg_mbps),
            unit.format_mbps(item.upload_avg_mbps),
            lat,
            format_bytes(item.total_bytes),
        );
    }
}

fn prompt_line(prompt: &str) -> Option<String> {
    print!("{prompt}");
    let _ = io::stdout().flush();
    let mut buf = String::new();
    match io::stdin().read_line(&mut buf) {
        Ok(0) => None,
        Ok(_) => Some(buf.trim().to_string()),
        Err(_) => None,
    }
}

async fn run_interactive_menu(
    node_manager: &NodeManager,
    storage: &Storage,
    settings: &speeddeck_core::AppSettings,
    unit: SpeedUnit,
    root_cancel: &CancellationToken,
) -> ExitCode {
    let _term = Term::stdout();
    loop {
        if root_cancel.is_cancelled() {
            return ExitCode::from(130);
        }
        let meta = node_manager.metadata().await;
        let src_label = match meta.source_mode {
            NodeSourceMode::Online => "在线最新",
            NodeSourceMode::Cached => "本地缓存",
            NodeSourceMode::EmbeddedSnapshot => "内置快照",
        };
        println!();
        println!(
            "  {}",
            style(format!("{APP_NAME} · {APP_CN_NAME} v{APP_VERSION}"))
                .cyan()
                .bold()
        );
        println!(
            "  {}",
            style(format!(
                "网络测速工具 | {} 个节点 · {} 省 · {} 运营商 [{}]",
                meta.total_nodes, meta.province_count, meta.isp_count, src_label
            ))
            .dim()
        );
        println!();
        println!("  1. 自动选择节点测速");
        println!("  2. 手动选择节点测速");
        println!("  3. 按省份选择");
        println!("  4. 按运营商选择");
        println!("  5. 批量测延迟");
        println!("  6. 查看节点列表");
        println!("  7. 更新节点库");
        println!("  8. 查看历史记录");
        println!("  0. 退出");
        println!();

        let Some(choice) = prompt_line("请输入选项 [0-8]: ") else {
            return ExitCode::SUCCESS;
        };

        let run_cancel = root_cancel.child_token();

        match choice.as_str() {
            "0" | "q" | "exit" => return ExitCode::SUCCESS,
            "1" => {
                let all = node_manager.all_nodes().await;
                log_info(false, "正在识别网络归属地/运营商并自动优选最低延迟节点...");
                let auto =
                    speeddeck_core::auto_select_best_node(&all, None, run_cancel.clone()).await;
                if !auto.geo.province.is_empty() || !auto.geo.isp.is_empty() {
                    log_info(
                        false,
                        &format!(
                            "识别网络: {} {} {}",
                            auto.geo.province, auto.geo.city, auto.geo.isp
                        ),
                    );
                }
                if let Some(best) = auto.best_node {
                    let _ = exec_single_speedtest(
                        best,
                        settings.test_config.clone(),
                        &settings.device_id,
                        storage,
                        unit,
                        false,
                        &run_cancel,
                    )
                    .await;
                } else {
                    log_warn("未找到可用节点或任务已取消");
                }
            }
            "2" => {
                let kw = prompt_line("请输入节点关键词（名称/城市/运营商，留空列出前 50 个）: ")
                    .unwrap_or_default();
                let filter = NodeFilter {
                    keyword: if kw.is_empty() { None } else { Some(kw) },
                    ..Default::default()
                };
                let mut list = node_manager.filter_nodes(&filter, None).await;
                if list.is_empty() {
                    log_warn("未找到匹配节点");
                    continue;
                }
                if list.len() > 50 && filter.keyword.is_none() {
                    list.truncate(50);
                }
                print_nodes_table(&list, None);
                if let Some(idx_str) =
                    prompt_line(&format!("请选择节点编号 [1-{}]（回车返回）: ", list.len()))
                {
                    if let Ok(idx) = idx_str.parse::<usize>() {
                        if idx >= 1 && idx <= list.len() {
                            let _ = exec_single_speedtest(
                                list[idx - 1].clone(),
                                settings.test_config.clone(),
                                &settings.device_id,
                                storage,
                                unit,
                                false,
                                &run_cancel,
                            )
                            .await;
                        }
                    }
                }
            }
            "3" => {
                let all = node_manager.all_nodes().await;
                let provinces: Vec<String> = all
                    .iter()
                    .map(|n| n.province.clone())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                for (i, p) in provinces.iter().enumerate() {
                    print!("  {:>2}) {:<8}", i + 1, p);
                    if (i + 1) % 4 == 0 {
                        println!();
                    }
                }
                println!();
                if let Some(p_idx) =
                    prompt_line(&format!("请选择省份编号 [1-{}]: ", provinces.len()))
                {
                    if let Ok(idx) = p_idx.parse::<usize>() {
                        if idx >= 1 && idx <= provinces.len() {
                            let prov = &provinces[idx - 1];
                            let list = node_manager
                                .filter_nodes(
                                    &NodeFilter {
                                        province: Some(prov.clone()),
                                        ..Default::default()
                                    },
                                    None,
                                )
                                .await;
                            print_nodes_table(&list, None);
                            if let Some(n_idx) = prompt_line(&format!(
                                "请选择节点编号 [1-{}]（回车返回）: ",
                                list.len()
                            )) {
                                if let Ok(ni) = n_idx.parse::<usize>() {
                                    if ni >= 1 && ni <= list.len() {
                                        let _ = exec_single_speedtest(
                                            list[ni - 1].clone(),
                                            settings.test_config.clone(),
                                            &settings.device_id,
                                            storage,
                                            unit,
                                            false,
                                            &run_cancel,
                                        )
                                        .await;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            "4" => {
                let all = node_manager.all_nodes().await;
                let isps: Vec<String> = all
                    .iter()
                    .map(|n| n.isp.clone())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                for (i, o) in isps.iter().enumerate() {
                    println!("  {}) {}", i + 1, o);
                }
                if let Some(o_idx) = prompt_line(&format!("请选择运营商编号 [1-{}]: ", isps.len()))
                {
                    if let Ok(idx) = o_idx.parse::<usize>() {
                        if idx >= 1 && idx <= isps.len() {
                            let isp = &isps[idx - 1];
                            let list = node_manager
                                .filter_nodes(
                                    &NodeFilter {
                                        isp: Some(isp.clone()),
                                        ..Default::default()
                                    },
                                    None,
                                )
                                .await;
                            log_info(
                                false,
                                &format!("{isp} 共有 {} 个节点，正在优选低延迟节点...", list.len()),
                            );
                            if let Some(best) = select_fastest_node(
                                &list,
                                settings.test_config.batch_concurrency,
                                &run_cancel,
                            )
                            .await
                            {
                                let _ = exec_single_speedtest(
                                    best,
                                    settings.test_config.clone(),
                                    &settings.device_id,
                                    storage,
                                    unit,
                                    false,
                                    &run_cancel,
                                )
                                .await;
                            }
                        }
                    }
                }
            }
            "5" => {
                let prov =
                    prompt_line("可选：输入省份筛选（留空测试全部节点）: ").unwrap_or_default();
                let isp =
                    prompt_line("可选：输入运营商筛选（留空测试全部运营商）: ").unwrap_or_default();
                let list = node_manager
                    .filter_nodes(
                        &NodeFilter {
                            province: if prov.is_empty() { None } else { Some(prov) },
                            isp: if isp.is_empty() { None } else { Some(isp) },
                            ..Default::default()
                        },
                        None,
                    )
                    .await;
                let _ = exec_batch_latency(&list, &settings.test_config, false, &run_cancel).await;
            }
            "6" => {
                let all = node_manager.all_nodes().await;
                print_nodes_table(&all, None);
            }
            "7" => match node_manager.refresh(true).await {
                Ok(out) => log_info(false, &out.message),
                Err(e) => log_err(&e.to_string()),
            },
            "8" => match storage.list_history(&HistoryQuery {
                limit: Some(20),
                ..Default::default()
            }) {
                Ok(items) => print_history_table(&items, unit),
                Err(e) => log_err(&format!("读取历史失败: {e}")),
            },
            _ => log_warn("无效选项，请输入 0-8"),
        }
    }
}
