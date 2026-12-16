import type {
  AutoSelectResult,
  NodeItem,
  RealtimeEvent,
  SpeedTestConfig,
  UserGeoInfo,
} from '../api/types';

interface PendingRpc {
  resolve: (value: unknown) => void;
  reject: (err: Error) => void;
  timer: number;
}

let initialized = false;
let ready = false;
let extVersion: string | null = null;
let nextReqId = 1;
const pending = new Map<number, PendingRpc>();
let statusListener: ((connected: boolean, version: string | null) => void) | null = null;
let eventListener: ((ev: RealtimeEvent) => void) | null = null;

function markReady(version: string) {
  const changed = !ready || extVersion !== version;
  ready = true;
  extVersion = version || '1.0.0';
  if (changed) {
    statusListener?.(true, extVersion);
  }
}

function handleWindowMessage(ev: MessageEvent) {
  if (ev.source !== window) return;
  const data = ev.data;
  if (!data || data.source !== 'speeddeck-ext') return;

  if (data.type === 'ready') {
    markReady(typeof data.version === 'string' ? data.version : '1.0.0');
    return;
  }

  if (data.type === 'rpc_response' && typeof data.reqId === 'number') {
    const entry = pending.get(data.reqId);
    if (!entry) return;
    pending.delete(data.reqId);
    clearTimeout(entry.timer);
    if (data.ok) {
      entry.resolve(data.data);
    } else {
      entry.reject(new Error(typeof data.error === 'string' ? data.error : '插件调用失败'));
    }
    return;
  }

  if (data.type === 'realtime_event' && data.event) {
    eventListener?.(data.event as RealtimeEvent);
  }
}

export function initExtensionBridge(
  onStatus: (connected: boolean, version: string | null) => void,
  onEvent: (ev: RealtimeEvent) => void
): () => void {
  statusListener = onStatus;
  eventListener = onEvent;

  if (!initialized && typeof window !== 'undefined') {
    initialized = true;
    window.addEventListener('message', handleWindowMessage);
  }

  const attrVer =
    typeof document !== 'undefined' ? document.documentElement.dataset.speeddeckExt : undefined;
  if (attrVer) {
    markReady(attrVer);
  } else if (typeof window !== 'undefined') {
    window.postMessage({ source: 'speeddeck-page', type: 'hello' }, '*');
  }

  return () => {
    statusListener = null;
    eventListener = null;
  };
}

export function isExtensionReady(): boolean {
  if (ready) return true;
  if (typeof document !== 'undefined' && document.documentElement.dataset.speeddeckExt) {
    markReady(document.documentElement.dataset.speeddeckExt);
    return true;
  }
  return false;
}

export function getExtensionVersion(): string | null {
  return extVersion;
}

export function probeExtension(timeoutMs = 700): Promise<boolean> {
  if (isExtensionReady()) return Promise.resolve(true);
  if (typeof window === 'undefined') return Promise.resolve(false);

  return new Promise((resolve) => {
    window.postMessage({ source: 'speeddeck-page', type: 'hello' }, '*');
    const started = Date.now();
    const check = () => {
      if (isExtensionReady()) {
        resolve(true);
        return;
      }
      if (Date.now() - started >= timeoutMs) {
        resolve(false);
        return;
      }
      window.setTimeout(check, 70);
    };
    window.setTimeout(check, 70);
  });
}

function toPlainClone<T>(value: T): T {
  try {
    return JSON.parse(JSON.stringify(value));
  } catch {
    return value;
  }
}

function callExtension<T>(
  action: string,
  payload: Record<string, unknown> = {},
  timeoutMs = 20000
): Promise<T> {
  if (!isExtensionReady()) {
    return Promise.reject(new Error('未检测到 SpeedDeck 浏览器直连插件，请先安装并启用插件'));
  }
  return new Promise<T>((resolve, reject) => {
    const reqId = nextReqId++;
    const timer = window.setTimeout(() => {
      pending.delete(reqId);
      reject(new Error('与直连插件通信超时，请刷新页面后重试'));
    }, timeoutMs);

    pending.set(reqId, {
      resolve: (val) => resolve(val as T),
      reject,
      timer,
    });

    try {
      // Strip Vue reactive Proxies so window.postMessage structured clone never throws DataCloneError
      const plainPayload = toPlainClone(payload);
      window.postMessage(
        {
          source: 'speeddeck-page',
          type: 'rpc',
          reqId,
          action,
          payload: plainPayload,
        },
        '*'
      );
    } catch (err) {
      clearTimeout(timer);
      pending.delete(reqId);
      reject(err instanceof Error ? err : new Error('无法向直连插件发送请求'));
    }
  });
}

export async function extPing(): Promise<{ version: string; node_count: number }> {
  return callExtension('ping_ext', {}, 4000);
}

export async function extDetectGeo(force = false): Promise<UserGeoInfo> {
  return callExtension('detect_geo', { force }, 12000);
}

export async function extAutoSelect(forceGeo = false): Promise<AutoSelectResult> {
  return callExtension('auto_select', { forceGeo }, 20000);
}

export async function extStartSpeedTest(
  candidates: NodeItem[],
  config: Partial<SpeedTestConfig>,
  taskId?: string
): Promise<{ task_id: string }> {
  return callExtension(
    'start_speedtest',
    {
      task_id: taskId,
      candidates,
      config,
    },
    10000
  );
}

export async function extStopSpeedTest(): Promise<{ stopped: boolean }> {
  return callExtension('stop_speedtest', {}, 5000);
}

export async function extStartBatchLatency(
  nodeIds: string[] | null,
  concurrency?: number
): Promise<{ task_id: string; total: number }> {
  return callExtension(
    'start_batch_latency',
    {
      node_ids: nodeIds,
      concurrency: concurrency ?? 24,
    },
    10000
  );
}

export async function extStopBatchLatency(): Promise<{ stopped: boolean }> {
  return callExtension('stop_batch_latency', {}, 5000);
}

export async function extRefreshNodes(): Promise<{ nodes: NodeItem[]; total_nodes: number }> {
  return callExtension('refresh_nodes', {}, 15000);
}
