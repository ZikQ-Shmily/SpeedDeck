import { reactive } from 'vue';
import { api, isTauriRuntime } from '../api/client';
import {
  extStartSpeedTest,
  extStopSpeedTest,
  isExtensionReady,
  probeExtension,
} from '../engine/extensionBridge';
import type {
  AppSettings,
  AuthStatus,
  BatchNodeResult,
  BatchTaskState,
  NodeCatalogMeta,
  NodeItem,
  RealtimeEvent,
  SpeedTaskState,
  SpeedTestResult,
  SystemInfo,
  ThemeMode,
  UpdateCheckResult,
  UserGeoInfo,
} from '../api/types';

export type NavTab = 'speedtest' | 'nodes' | 'history' | 'settings' | 'about';

export interface ToastItem {
  id: number;
  kind: 'info' | 'success' | 'error';
  message: string;
}

const DEFAULT_SETTINGS: AppSettings = {
  theme: 'system',
  speed_unit: 'mbps',
  locale: 'zh-CN',
  auto_refresh_nodes: true,
  node_refresh_interval_hours: 6,
  hide_ip_in_export: true,
  device_id: '',
  test_config: {
    download_threads: 6,
    upload_threads: 4,
    duration_secs: 8,
    warmup_secs: 2,
    connect_timeout_secs: 5,
    latency_count: 6,
    batch_concurrency: 24,
    mode: 'full',
    bandwidth_hint_mbps: 200,
    max_traffic_mb: null,
  },
};

export const appStore = reactive({
  initialized: false,
  loading: false,
  activeTab: 'speedtest' as NavTab,
  wsConnected: false,

  // Browser Direct Extension State (Web mode)
  extensionReady: false,
  extensionVersion: null as string | null,
  checkingExtension: false,

  // Automatic Optimal Node Selection State
  autoNodeMode: true,
  autoSelecting: false,
  autoCandidates: [] as NodeItem[],
  userGeo: null as UserGeoInfo | null,

  systemInfo: null as SystemInfo | null,
  auth: {
    needs_setup: false,
    authenticated: true,
    username: null,
    csrf_token: null,
  } as AuthStatus,

  nodes: [] as NodeItem[],
  nodeMeta: null as NodeCatalogMeta | null,
  favorites: new Set<string>(),
  selectedNodeId: '' as string,

  settings: { ...DEFAULT_SETTINGS, test_config: { ...DEFAULT_SETTINGS.test_config } } as AppSettings,
  history: [] as SpeedTestResult[],

  speedTask: null as SpeedTaskState | null,
  batchTask: null as BatchTaskState | null,
  batchResults: {} as Record<string, BatchNodeResult>,

  toasts: [] as ToastItem[],
  nextToastId: 1,
  availableUpdate: null as UpdateCheckResult | null,
});

let unsubscribeEvents: (() => void) | null = null;
let systemDarkQuery: MediaQueryList | null = null;
let autoSelectTriggered = false;

export function notify(message: string, kind: 'info' | 'success' | 'error' = 'info'): void {
  const id = appStore.nextToastId++;
  appStore.toasts.push({ id, kind, message });
  window.setTimeout(() => {
    const idx = appStore.toasts.findIndex((t) => t.id === id);
    if (idx >= 0) appStore.toasts.splice(idx, 1);
  }, 4200);
}

export function applyTheme(mode: ThemeMode): void {
  if (typeof window === 'undefined') return;
  if (!systemDarkQuery) {
    systemDarkQuery = window.matchMedia('(prefers-color-scheme: dark)');
    systemDarkQuery.addEventListener('change', () => {
      if (appStore.settings.theme === 'system') {
        document.documentElement.dataset.theme = systemDarkQuery?.matches ? 'dark' : 'light';
      }
    });
  }
  const resolved = mode === 'system' ? (systemDarkQuery.matches ? 'dark' : 'light') : mode;
  document.documentElement.dataset.theme = resolved;
}

export function getSelectedNode(): NodeItem | null {
  if (!appStore.nodes.length) return null;
  const found = appStore.nodes.find((n) => n.id === appStore.selectedNodeId);
  return found || appStore.nodes[0];
}

export function selectNode(nodeId: string, manual = false): void {
  appStore.selectedNodeId = nodeId;
  if (manual) {
    appStore.autoNodeMode = false;
  }
  try {
    localStorage.setItem('speeddeck.selectedNodeId', nodeId);
    localStorage.setItem('speeddeck.autoNodeMode', appStore.autoNodeMode ? '1' : '0');
  } catch {
    // ignore storage quota errors
  }
}

export function handleRealtimeEvent(ev: RealtimeEvent): void {
  if (ev.type === 'snapshot') {
    if (isTauriRuntime() || ev.payload.speed_test) {
      appStore.speedTask = ev.payload.speed_test;
    }
    appStore.batchTask = ev.payload.batch_latency;
    if (ev.payload.batch_latency?.results) {
      appStore.batchResults = {
        ...appStore.batchResults,
        ...ev.payload.batch_latency.results,
      };
    }
    return;
  }

  if (ev.type === 'speed_test_progress') {
    const p = ev.payload;
    // If auto-failover switched to a responsive backup node, reflect it immediately
    if (p.node?.id && p.node.id !== appStore.selectedNodeId) {
      appStore.selectedNodeId = p.node.id;
    }
    if (!appStore.speedTask || appStore.speedTask.task_id !== p.task_id) {
      appStore.speedTask = {
        task_id: p.task_id,
        running: p.phase !== 'completed' && p.phase !== 'cancelled' && p.phase !== 'failed',
        node: p.node,
        phase: p.phase,
        progress_pct: p.progress_pct,
        current_mbps: p.current_mbps,
        download_avg_mbps: p.download_avg_mbps,
        download_peak_mbps: p.download_peak_mbps,
        upload_avg_mbps: p.upload_avg_mbps,
        upload_peak_mbps: p.upload_peak_mbps,
        latency: p.latency,
        bytes_downloaded: p.bytes_downloaded,
        bytes_uploaded: p.bytes_uploaded,
        samples: p.sample ? [p.sample] : [],
        result: null,
        error: null,
      };
    } else {
      const cur = appStore.speedTask;
      cur.node = p.node;
      cur.running = p.phase !== 'completed' && p.phase !== 'cancelled' && p.phase !== 'failed';
      cur.phase = p.phase;
      cur.progress_pct = p.progress_pct;
      cur.current_mbps = p.current_mbps;
      cur.download_avg_mbps = p.download_avg_mbps;
      cur.download_peak_mbps = p.download_peak_mbps;
      cur.upload_avg_mbps = p.upload_avg_mbps;
      cur.upload_peak_mbps = p.upload_peak_mbps;
      if (p.latency) cur.latency = p.latency;
      cur.bytes_downloaded = p.bytes_downloaded;
      cur.bytes_uploaded = p.bytes_uploaded;
      if (p.sample) cur.samples.push(p.sample);
    }
    return;
  }

  if (ev.type === 'speed_test_completed') {
    const res = ev.payload;
    if (res.node?.id) {
      appStore.selectedNodeId = res.node.id;
    }
    if (appStore.speedTask) {
      appStore.speedTask.running = false;
      appStore.speedTask.node = res.node;
      appStore.speedTask.phase = 'completed';
      appStore.speedTask.progress_pct = 100;
      appStore.speedTask.current_mbps = 0;
      appStore.speedTask.download_avg_mbps = res.download_avg_mbps;
      appStore.speedTask.download_peak_mbps = res.download_peak_mbps;
      appStore.speedTask.upload_avg_mbps = res.upload_avg_mbps;
      appStore.speedTask.upload_peak_mbps = res.upload_peak_mbps;
      appStore.speedTask.latency = res.latency;
      appStore.speedTask.bytes_downloaded = res.bytes_downloaded;
      appStore.speedTask.bytes_uploaded = res.bytes_uploaded;
      appStore.speedTask.samples = res.samples;
      appStore.speedTask.result = res;
      appStore.speedTask.error = null;
    }
    api.saveHistory(res).catch(() => {});
    appStore.history = [res, ...appStore.history.filter((h) => h.id !== res.id)].slice(0, 200);
    notify(`测速完成：${res.node.name}`, 'success');
    return;
  }

  if (ev.type === 'speed_test_error') {
    if (appStore.speedTask && appStore.speedTask.task_id === ev.payload.task_id) {
      appStore.speedTask.running = false;
      appStore.speedTask.current_mbps = 0;
      appStore.speedTask.error = ev.payload.message;
    }
    notify(ev.payload.message, 'error');
    return;
  }

  if (ev.type === 'batch_latency_progress') {
    const p = ev.payload;
    if (appStore.batchTask && appStore.batchTask.task_id !== p.task_id && appStore.batchTask.running) {
      return;
    }
    if (!appStore.batchTask || appStore.batchTask.task_id !== p.task_id) {
      appStore.batchTask = {
        task_id: p.task_id,
        running: !p.finished,
        total: p.total,
        completed: p.completed,
        available: p.available,
        timeout_count: p.timeout_count,
        failed_count: p.failed_count,
        cancelled_count: p.cancelled_count,
        remaining: p.remaining,
        was_cancelled: p.was_cancelled,
        elapsed_ms: p.elapsed_ms,
        results: {},
      };
    } else {
      const bt = appStore.batchTask;
      bt.running = !p.finished;
      bt.total = p.total;
      bt.completed = p.completed;
      bt.available = p.available;
      bt.timeout_count = p.timeout_count;
      bt.failed_count = p.failed_count;
      bt.cancelled_count = p.cancelled_count;
      bt.remaining = p.remaining;
      bt.was_cancelled = p.was_cancelled;
      bt.elapsed_ms = p.elapsed_ms;
    }
    if (p.latest) {
      appStore.batchResults[p.latest.node_id] = p.latest;
    }
  }
}

export async function checkExtensionNow(): Promise<boolean> {
  if (isTauriRuntime()) return true;
  appStore.checkingExtension = true;
  try {
    const ok = await probeExtension(900);
    appStore.extensionReady = ok;
    appStore.wsConnected = ok;
    if (ok) {
      notify('已检测到 SpeedDeck 浏览器直连插件，正在自动优选节点...', 'success');
      if (appStore.autoNodeMode && appStore.nodes.length) {
        void runAutoSelectNode(false);
      }
    } else {
      notify('尚未检测到插件：请先解压并加载扩展程序后重试', 'info');
    }
    return ok;
  } finally {
    appStore.checkingExtension = false;
  }
}

export async function runAutoSelectNode(forceGeo = false, silent = false): Promise<NodeItem | null> {
  if (!appStore.nodes.length) return null;
  appStore.autoNodeMode = true;
  try {
    localStorage.setItem('speeddeck.autoNodeMode', '1');
  } catch {
    // ignore
  }

  if (!isTauriRuntime() && !isExtensionReady()) {
    return getSelectedNode();
  }

  appStore.autoSelecting = true;
  try {
    const res = await api.autoSelectNode(forceGeo);
    appStore.userGeo = res.geo;
    for (const p of res.probes || []) {
      appStore.batchResults[p.node_id] = p;
    }
    if (res.candidates?.length) {
      appStore.autoCandidates = res.candidates;
    }
    if (res.best_node) {
      appStore.selectedNodeId = res.best_node.id;
      try {
        localStorage.setItem('speeddeck.selectedNodeId', res.best_node.id);
      } catch {
        // ignore
      }
      if (!silent) {
        const latStr = res.best_latency_ms != null ? ` (${res.best_latency_ms.toFixed(1)} ms)` : '';
        notify(`已自动优选节点：${res.best_node.name}${latStr}`, 'success');
      }
      return res.best_node;
    }
    return getSelectedNode();
  } catch (e) {
    if (!silent) {
      notify(e instanceof Error ? e.message : '自动优选节点失败', 'error');
    }
    return getSelectedNode();
  } finally {
    appStore.autoSelecting = false;
  }
}

export async function startActiveSpeedTest(explicitNode?: NodeItem): Promise<void> {
  if (isTauriRuntime()) {
    const target = explicitNode || getSelectedNode();
    if (!target) throw new Error('暂无可用测速节点');
    await api.startSpeedTest(target.id, appStore.settings.test_config);
    return;
  }

  if (!appStore.extensionReady && !(await probeExtension(400))) {
    throw new Error('请先安装并启用 SpeedDeck 浏览器直连插件，测速流量将直接从浏览器发往官方节点（0 服务器流量）');
  }

  if (appStore.speedTask?.running) {
    throw new Error('当前已有测速任务正在运行，请先停止或等待完成');
  }

  let candidates: NodeItem[];
  if (explicitNode) {
    // Manual single node test
    appStore.autoNodeMode = false;
    selectNode(explicitNode.id, true);
    candidates = [explicitNode];
  } else if (appStore.autoNodeMode) {
    if (!appStore.autoCandidates.length) {
      await runAutoSelectNode(false, true);
    }
    const primary = getSelectedNode();
    candidates = appStore.autoCandidates.length
      ? appStore.autoCandidates
      : primary
        ? [primary]
        : [];
  } else {
    const manualNode = getSelectedNode();
    candidates = manualNode ? [manualNode] : [];
  }

  if (!candidates.length) {
    throw new Error('暂无可用测速节点，请先刷新节点库');
  }

  const { task_id } = await extStartSpeedTest(candidates, { ...appStore.settings.test_config });
  appStore.speedTask = {
    task_id,
    running: true,
    node: candidates[0],
    phase: 'preparing',
    progress_pct: 2,
    current_mbps: 0,
    download_avg_mbps: 0,
    download_peak_mbps: 0,
    upload_avg_mbps: 0,
    upload_peak_mbps: 0,
    latency: null,
    bytes_downloaded: 0,
    bytes_uploaded: 0,
    samples: [],
    result: null,
    error: null,
  };
}

export async function stopActiveSpeedTest(): Promise<void> {
  if (isTauriRuntime()) {
    await api.stopSpeedTest();
    return;
  }
  if (appStore.extensionReady) {
    await extStopSpeedTest().catch(() => {});
  }
  if (appStore.speedTask?.running) {
    appStore.speedTask.running = false;
    appStore.speedTask.phase = 'cancelled';
    appStore.speedTask.current_mbps = 0;
  }
}

export async function bootstrapApp(): Promise<void> {
  appStore.loading = true;
  try {
    appStore.systemInfo = await api.getSystemInfo();
    appStore.auth = await api.getAuthStatus();
    await loadAuthenticatedData();
  } catch (e) {
    notify(e instanceof Error ? e.message : '初始化应用失败', 'error');
  } finally {
    appStore.loading = false;
    appStore.initialized = true;
  }
}

export async function loadAuthenticatedData(): Promise<void> {
  const [nodesPayload, settings, history, snapshot] = await Promise.all([
    api.getNodes(),
    api.getSettings(),
    api.listHistory({ limit: 200 }),
    api.getTaskSnapshot(),
  ]);

  appStore.nodes = nodesPayload.nodes;
  appStore.nodeMeta = nodesPayload.meta;
  appStore.favorites = new Set(nodesPayload.favorites);
  appStore.settings = settings;
  applyTheme(settings.theme);
  appStore.history = history;

  // Restore saved auto mode (defaults to true so users don't have to manually hunt nodes!)
  const savedAuto = (() => {
    try {
      return localStorage.getItem('speeddeck.autoNodeMode');
    } catch {
      return null;
    }
  })();
  appStore.autoNodeMode = savedAuto !== '0';

  const savedNode = (() => {
    try {
      return localStorage.getItem('speeddeck.selectedNodeId') || '';
    } catch {
      return '';
    }
  })();
  if (savedNode && appStore.nodes.some((n) => n.id === savedNode)) {
    appStore.selectedNodeId = savedNode;
  } else if (appStore.nodes.length) {
    const firstHttp = appStore.nodes.find((n) => n.port === 65499) || appStore.nodes[0];
    appStore.selectedNodeId = firstHttp.id;
  }

  if (isTauriRuntime() || snapshot.speed_test) {
    appStore.speedTask = snapshot.speed_test;
  }
  appStore.batchTask = snapshot.batch_latency;
  if (snapshot.batch_latency?.results) {
    appStore.batchResults = { ...snapshot.batch_latency.results };
  }

  if (unsubscribeEvents) {
    unsubscribeEvents();
  }
  unsubscribeEvents = api.subscribeEvents(handleRealtimeEvent, (connected, version) => {
    appStore.wsConnected = connected;
    if (!isTauriRuntime()) {
      appStore.extensionReady = connected;
      appStore.extensionVersion = version ?? null;
      if (connected && appStore.autoNodeMode && !autoSelectTriggered && appStore.nodes.length) {
        autoSelectTriggered = true;
        void runAutoSelectNode(false, true);
      }
    }
  });

  // Auto-select optimal node on startup for Desktop, or probe extension for Cloudflare Pages Web
  if (isTauriRuntime()) {
    if (appStore.autoNodeMode && !autoSelectTriggered && appStore.nodes.length) {
      autoSelectTriggered = true;
      void runAutoSelectNode(false, true);
    }
    // Non-blocking background update check for Desktop client
    api
      .checkUpdate()
      .then((res) => {
        if (res.has_update) {
          appStore.availableUpdate = res;
        }
      })
      .catch(() => {});
  } else {
    const ok = await probeExtension(450);
    appStore.extensionReady = ok;
    appStore.wsConnected = ok;
    if (ok && appStore.autoNodeMode && !autoSelectTriggered && appStore.nodes.length) {
      autoSelectTriggered = true;
      void runAutoSelectNode(false, true);
    }
  }
}

export function disconnectRealtime(): void {
  if (unsubscribeEvents) {
    unsubscribeEvents();
    unsubscribeEvents = null;
  }
  appStore.wsConnected = false;
}
