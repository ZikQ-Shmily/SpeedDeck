import {
  extAutoSelect,
  extRefreshNodes,
  extStartBatchLatency,
  extStopBatchLatency,
  initExtensionBridge,
  isExtensionReady,
} from '../engine/extensionBridge';
import type {
  AppSettings,
  AuthStatus,
  AutoSelectResult,
  NodeCatalogMeta,
  NodeItem,
  NodesPayload,
  RealtimeEvent,
  RefreshOutcome,
  SpeedTestConfig,
  SpeedTestResult,
  SystemInfo,
  TaskSnapshot,
  UpdateCheckResult,
  UpdateProgressEvent,
} from './types';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

const OFFICIAL_NODE_URL =
  'https://raw.githubusercontent.com/ZikQ-Shmily/speedtaier-ios/main/serverlist_decrypted.json';
const REPO_URL = 'https://github.com/ZikQ-Shmily/SpeedDeck';
const APP_VERSION = '1.0.2';

const STATIC_SYSTEM_INFO: SystemInfo = {
  app_name: 'SpeedDeck',
  version: APP_VERSION,
  runtime_mode: 'web',
  executor_label: 'Browser Direct (Cloudflare Pages)',
  repo_url: REPO_URL,
  node_source_url: OFFICIAL_NODE_URL,
};

const LS_FAVORITES = 'speeddeck.favorites.v1';
const LS_HISTORY = 'speeddeck.history.v1';
const LS_SETTINGS = 'speeddeck.settings.v1';
const LS_NODES_CACHE = 'speeddeck.nodes.cache.v1';

const DEFAULT_WEB_SETTINGS: AppSettings = {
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

function readLocalJson<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return fallback;
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

function writeLocalJson(key: string, val: unknown): void {
  try {
    localStorage.setItem(key, JSON.stringify(val));
  } catch {
    // ignore storage quota errors
  }
}

async function sha256Hex(input: string): Promise<string> {
  const buf = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(input));
  return Array.from(new Uint8Array(buf))
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('');
}

async function normalizeStaticNodes(
  rawList: Array<Record<string, unknown>>,
  sourceMode: 'online' | 'cached' | 'embedded_snapshot'
): Promise<{ nodes: NodeItem[]; meta: NodeCatalogMeta }> {
  const seen = new Set<string>();
  const nodes: NodeItem[] = [];
  for (const row of rawList) {
    const ip = String(row.ip || '').trim();
    const port = Number(row.port);
    const name = String(row.name || '').trim();
    const province = String(row.p || row.province || '').trim();
    const city = String(row.c || row.city || '').trim();
    const isp = String(row.o || row.isp || '').trim();
    if (!ip || !Number.isInteger(port) || port < 1 || port > 65535 || !name) continue;
    const key = `${ip}:${port}`;
    if (seen.has(key)) continue;
    seen.add(key);
    const digest = await sha256Hex(key);
    nodes.push({ id: `sd_${digest.slice(0, 12)}`, ip, port, name, province, city, isp });
  }
  const provinces = Array.from(new Set(nodes.map((n) => n.province).filter(Boolean))).sort();
  const isps = Array.from(new Set(nodes.map((n) => n.isp).filter(Boolean))).sort();
  const nowIso = new Date().toISOString();
  const meta: NodeCatalogMeta = {
    total_nodes: nodes.length,
    province_count: provinces.length,
    isp_count: isps.length,
    provinces,
    isps,
    last_updated_at: nowIso,
    last_checked_at: nowIso,
    source_url: OFFICIAL_NODE_URL,
    source_mode: sourceMode,
    etag: null,
    last_modified: null,
    sha256: '',
    can_rollback: false,
    last_error: null,
  };
  return { nodes, meta };
}

function maskIp(ip: string): string {
  const parts = ip.split('.');
  if (parts.length === 4) {
    return `${parts[0]}.${parts[1]}.*.*`;
  }
  return '***';
}

function csvEscape(val: string | number): string {
  const s = String(val);
  if (s.includes(',') || s.includes('"') || s.includes('\n')) {
    return `"${s.replace(/"/g, '""')}"`;
  }
  return s;
}

async function tauriInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<T>(cmd, args);
}

export const api = {
  async getSystemInfo(): Promise<SystemInfo> {
    if (isTauriRuntime()) {
      return tauriInvoke<SystemInfo>('get_system_info');
    }
    return STATIC_SYSTEM_INFO;
  },

  async getAuthStatus(): Promise<AuthStatus> {
    return {
      needs_setup: false,
      authenticated: true,
      username: isTauriRuntime() ? 'desktop' : null,
      csrf_token: null,
    };
  },

  async getNodes(): Promise<NodesPayload> {
    if (isTauriRuntime()) {
      return tauriInvoke<NodesPayload>('get_nodes');
    }
    const localFavs = readLocalJson<string[]>(LS_FAVORITES, []);
    const cached = readLocalJson<{ nodes: NodeItem[]; meta: NodeCatalogMeta } | null>(
      LS_NODES_CACHE,
      null
    );
    if (cached && Array.isArray(cached.nodes) && cached.nodes.length > 20) {
      return { nodes: cached.nodes, meta: cached.meta, favorites: localFavs };
    }
    const resp = await fetch('/nodes.json', { cache: 'no-cache' });
    if (!resp.ok) {
      throw new Error(`加载内置官方节点库失败 (HTTP ${resp.status})`);
    }
    const raw = (await resp.json()) as Array<Record<string, unknown>>;
    const normalized = await normalizeStaticNodes(raw, 'embedded_snapshot');
    return { nodes: normalized.nodes, meta: normalized.meta, favorites: localFavs };
  },

  async refreshNodes(force = true): Promise<RefreshOutcome> {
    if (isTauriRuntime()) {
      return tauriInvoke<RefreshOutcome>('refresh_nodes', { force });
    }
    if (isExtensionReady()) {
      try {
        const ext = await extRefreshNodes();
        const provinces = Array.from(new Set(ext.nodes.map((n) => n.province).filter(Boolean))).sort();
        const isps = Array.from(new Set(ext.nodes.map((n) => n.isp).filter(Boolean))).sort();
        const nowIso = new Date().toISOString();
        const meta: NodeCatalogMeta = {
          total_nodes: ext.total_nodes,
          province_count: provinces.length,
          isp_count: isps.length,
          provinces,
          isps,
          last_updated_at: nowIso,
          last_checked_at: nowIso,
          source_url: OFFICIAL_NODE_URL,
          source_mode: 'online',
          etag: null,
          last_modified: null,
          sha256: '',
          can_rollback: false,
          last_error: null,
        };
        writeLocalJson(LS_NODES_CACHE, { nodes: ext.nodes, meta });
        return {
          updated: true,
          not_modified: false,
          total_nodes: ext.total_nodes,
          message: `已由浏览器直连更新 ${ext.total_nodes} 个官方节点`,
          meta,
        };
      } catch {
        // fallback to direct GitHub Raw fetch
      }
    }

    // Prefer same-origin Cloudflare Pages distributor (/dl/nodes.json) so mainland China
    // users can refresh the official node catalog without requiring direct GitHub access.
    let raw: Array<Record<string, unknown>> | null = null;
    try {
      const mirrorResp = await fetch('/dl/nodes.json', { cache: 'no-store' });
      if (mirrorResp.ok) {
        const parsed = await mirrorResp.json();
        if (Array.isArray(parsed) && parsed.length > 20) {
          raw = parsed as Array<Record<string, unknown>>;
        }
      }
    } catch {
      // fall back to direct GitHub Raw fetch
    }

    if (!raw) {
      const directResp = await fetch(OFFICIAL_NODE_URL, { cache: 'no-store' });
      if (!directResp.ok) {
        throw new Error(`从官方源更新节点库失败 (HTTP ${directResp.status})`);
      }
      raw = (await directResp.json()) as Array<Record<string, unknown>>;
    }

    const normalized = await normalizeStaticNodes(raw, 'online');
    writeLocalJson(LS_NODES_CACHE, normalized);
    return {
      updated: true,
      not_modified: false,
      total_nodes: normalized.nodes.length,
      message: `已从官方源更新 ${normalized.nodes.length} 个节点`,
      meta: normalized.meta,
    };
  },

  async rollbackNodes(): Promise<NodesPayload> {
    if (isTauriRuntime()) {
      return tauriInvoke<NodesPayload>('rollback_nodes');
    }
    return this.clearNodeCache();
  },

  async clearNodeCache(): Promise<NodesPayload> {
    if (isTauriRuntime()) {
      return tauriInvoke<NodesPayload>('clear_node_cache');
    }
    try {
      localStorage.removeItem(LS_NODES_CACHE);
    } catch {
      // ignore
    }
    return this.getNodes();
  },

  async autoSelectNode(forceGeo = false): Promise<AutoSelectResult> {
    if (isTauriRuntime()) {
      return tauriInvoke<AutoSelectResult>('auto_select_node');
    }
    return extAutoSelect(forceGeo);
  },

  async toggleFavorite(nodeId: string): Promise<{ node_id: string; favorite: boolean }> {
    if (isTauriRuntime()) {
      const favorite = await tauriInvoke<boolean>('toggle_favorite', { nodeId });
      return { node_id: nodeId, favorite };
    }
    const favs = new Set(readLocalJson<string[]>(LS_FAVORITES, []));
    let favorite = false;
    if (favs.has(nodeId)) {
      favs.delete(nodeId);
      favorite = false;
    } else {
      favs.add(nodeId);
      favorite = true;
    }
    writeLocalJson(LS_FAVORITES, Array.from(favs));
    return { node_id: nodeId, favorite };
  },

  async startSpeedTest(nodeId: string, config?: Partial<SpeedTestConfig>): Promise<{ task_id: string }> {
    if (isTauriRuntime()) {
      const task_id = await tauriInvoke<string>('start_speedtest', {
        nodeId,
        config: config ?? null,
      });
      return { task_id };
    }
    throw new Error('网页版请通过浏览器直连插件启动测速');
  },

  async stopSpeedTest(): Promise<{ stopped: boolean }> {
    if (isTauriRuntime()) {
      const stopped = await tauriInvoke<boolean>('stop_speedtest');
      return { stopped };
    }
    return { stopped: true };
  },

  async startBatchLatency(
    nodeIds: string[] | null,
    concurrency?: number
  ): Promise<{ task_id: string; total: number }> {
    if (isTauriRuntime()) {
      return tauriInvoke<{ task_id: string; total: number }>('start_batch_latency', {
        nodeIds,
        concurrency: concurrency ?? null,
      });
    }
    return extStartBatchLatency(nodeIds, concurrency);
  },

  async stopBatchLatency(): Promise<{ stopped: boolean }> {
    if (isTauriRuntime()) {
      const stopped = await tauriInvoke<boolean>('stop_batch_latency');
      return { stopped };
    }
    return extStopBatchLatency();
  },

  async getTaskSnapshot(): Promise<TaskSnapshot> {
    if (isTauriRuntime()) {
      return tauriInvoke<TaskSnapshot>('get_task_snapshot');
    }
    return { speed_test: null, batch_latency: null };
  },

  async listHistory(params?: {
    keyword?: string;
    node_id?: string;
    from?: string;
    to?: string;
    limit?: number;
  }): Promise<SpeedTestResult[]> {
    if (isTauriRuntime()) {
      return tauriInvoke<SpeedTestResult[]>('list_history', {
        keyword: params?.keyword || null,
        nodeId: params?.node_id || null,
        from: params?.from || null,
        to: params?.to || null,
        limit: params?.limit ?? 200,
      });
    }
    let items = readLocalJson<SpeedTestResult[]>(LS_HISTORY, []);
    if (params?.node_id) {
      items = items.filter((r) => r.node.id === params.node_id);
    }
    if (params?.keyword) {
      const kw = params.keyword.toLowerCase();
      items = items.filter((r) =>
        `${r.node.name} ${r.node.province} ${r.node.city} ${r.node.isp}`.toLowerCase().includes(kw)
      );
    }
    if (params?.from) {
      items = items.filter((r) => r.created_at >= params.from!);
    }
    if (params?.to) {
      items = items.filter((r) => r.created_at <= params.to!);
    }
    return items.slice(0, params?.limit ?? 200);
  },

  async saveHistory(result: SpeedTestResult): Promise<void> {
    if (isTauriRuntime()) return;
    const items = readLocalJson<SpeedTestResult[]>(LS_HISTORY, []);
    const next = [result, ...items.filter((h) => h.id !== result.id)].slice(0, 200);
    writeLocalJson(LS_HISTORY, next);
  },

  async deleteHistory(id: string): Promise<void> {
    if (isTauriRuntime()) {
      await tauriInvoke('delete_history', { id });
      return;
    }
    const items = readLocalJson<SpeedTestResult[]>(LS_HISTORY, []);
    writeLocalJson(
      LS_HISTORY,
      items.filter((h) => h.id !== id)
    );
  },

  async clearHistory(): Promise<void> {
    if (isTauriRuntime()) {
      await tauriInvoke('clear_history');
      return;
    }
    writeLocalJson(LS_HISTORY, []);
  },

  async exportHistoryCsv(hideIp: boolean): Promise<string> {
    if (isTauriRuntime()) {
      return tauriInvoke<string>('export_history_csv', { hideIp });
    }
    const items = readLocalJson<SpeedTestResult[]>(LS_HISTORY, []);
    const header =
      'id,created_at,node_name,province,city,isp,node_ip,node_port,mode,download_avg_mbps,download_peak_mbps,upload_avg_mbps,upload_peak_mbps,latency_avg_ms,jitter_ms,fail_rate_pct,duration_secs,total_bytes,executor\n';
    const rows = items.map((r) =>
      [
        r.id,
        r.created_at,
        r.node.name,
        r.node.province,
        r.node.city,
        r.node.isp,
        hideIp ? maskIp(r.node.ip) : r.node.ip,
        r.node.port,
        r.mode,
        r.download_avg_mbps,
        r.download_peak_mbps,
        r.upload_avg_mbps,
        r.upload_peak_mbps,
        r.latency.avg_ms ?? '',
        r.latency.jitter_ms ?? '',
        r.latency.tcp_fail_rate_pct,
        r.duration_secs,
        r.total_bytes,
        r.executor_label,
      ]
        .map(csvEscape)
        .join(',')
    );
    return header + rows.join('\n');
  },

  async getSettings(): Promise<AppSettings> {
    if (isTauriRuntime()) {
      return tauriInvoke<AppSettings>('get_settings');
    }
    const saved = readLocalJson<Partial<AppSettings>>(LS_SETTINGS, {});
    return {
      ...DEFAULT_WEB_SETTINGS,
      ...saved,
      test_config: {
        ...DEFAULT_WEB_SETTINGS.test_config,
        ...(saved.test_config || {}),
      },
    };
  },

  async saveSettings(settings: AppSettings): Promise<AppSettings> {
    if (isTauriRuntime()) {
      return tauriInvoke<AppSettings>('save_settings', { settings });
    }
    writeLocalJson(LS_SETTINGS, settings);
    return settings;
  },

  async checkUpdate(): Promise<UpdateCheckResult> {
    if (isTauriRuntime()) {
      return tauriInvoke<UpdateCheckResult>('check_update');
    }
    const compareSemver = (latest: string, current: string): boolean => {
      const parse = (s: string) =>
        s
          .trim()
          .replace(/^v/i, '')
          .split('-')[0]
          .split('.')
          .map((n) => Number.parseInt(n, 10) || 0);
      const a = parse(latest);
      const b = parse(current);
      for (let i = 0; i < 3; i++) {
        if ((a[i] || 0) !== (b[i] || 0)) return (a[i] || 0) > (b[i] || 0);
      }
      return false;
    };

    try {
      let tag: string | null = null;
      let releaseUrl = `${REPO_URL}/releases`;
      try {
        const cfResp = await fetch('/dl/latest', { cache: 'no-store' });
        if (cfResp.ok) {
          const cfJson = (await cfResp.json()) as { tag_name?: string };
          if (cfJson.tag_name) {
            tag = cfJson.tag_name;
            releaseUrl = `${REPO_URL}/releases/tag/${tag}`;
          }
        }
      } catch {
        // fallback to GitHub API
      }

      if (!tag) {
        const resp = await fetch('https://api.github.com/repos/ZikQ-Shmily/SpeedDeck/releases/latest');
        if (resp.ok) {
          const json = (await resp.json()) as { tag_name?: string; html_url?: string };
          tag = json.tag_name ?? null;
          releaseUrl = json.html_url || `${REPO_URL}/releases`;
        }
      }

      if (tag) {
        const currentTag = `v${APP_VERSION}`;
        const hasUpdate = compareSemver(tag, APP_VERSION);
        return {
          current_version: APP_VERSION,
          latest_version: tag,
          has_update: hasUpdate,
          release_url: releaseUrl,
          can_auto_update: false,
          message: hasUpdate ? `发现新版本 ${tag}（当前 ${currentTag}）` : `当前已是最新版本 (${tag})`,
        };
      }
    } catch {
      // ignore network error
    }
    return {
      current_version: APP_VERSION,
      latest_version: null,
      has_update: false,
      release_url: `${REPO_URL}/releases`,
      can_auto_update: false,
      message: `当前版本 v${APP_VERSION}`,
    };
  },

  async installUpdate(tag?: string | null): Promise<void> {
    if (!isTauriRuntime()) {
      throw new Error('仅桌面客户端支持应用内自动更新');
    }
    return tauriInvoke<void>('install_update', { tag: tag ?? null });
  },

  async openExternalUrl(url: string): Promise<void> {
    if (isTauriRuntime()) {
      await tauriInvoke<void>('open_external_url', { url });
      return;
    }
    window.open(url, '_blank', 'noopener,noreferrer');
  },

  subscribeUpdateProgress(onProgress: (ev: UpdateProgressEvent) => void): () => void {
    if (!isTauriRuntime()) return () => {};
    let closed = false;
    let unlisten: (() => void) | null = null;
    import('@tauri-apps/api/event').then(async ({ listen }) => {
      if (closed) return;
      unlisten = await listen<UpdateProgressEvent>('speeddeck-update-progress', (event) => {
        onProgress(event.payload);
      });
    });
    return () => {
      closed = true;
      unlisten?.();
    };
  },

  subscribeEvents(
    onEvent: (ev: RealtimeEvent) => void,
    onStatus?: (connected: boolean, extVersion?: string | null) => void
  ): () => void {
    if (isTauriRuntime()) {
      let closed = false;
      let unlisten: (() => void) | null = null;
      import('@tauri-apps/api/event').then(async ({ listen }) => {
        if (closed) return;
        unlisten = await listen<RealtimeEvent>('speeddeck-event', (event) => {
          onEvent(event.payload);
        });
        onStatus?.(true, null);
      });
      return () => {
        closed = true;
        unlisten?.();
      };
    }

    return initExtensionBridge((connected, version) => {
      onStatus?.(connected, version);
    }, onEvent);
  },
};
