import {
  autoSelectBestNode,
  detectUserGeo,
  OFFICIAL_NODE_LIST_URL,
  runDirectBatchLatency,
  runDirectSpeedTest,
  validateAndNormalizeNodes,
} from './core.js';

const EXT_VERSION = '1.0.2';

let catalogNodes = [];
let allowById = new Map();
let allowByAddr = new Map();
let catalogReadyPromise = null;
let cachedGeo = null;
let cachedGeoAt = 0;

let activeSpeedAbort = null;
let activeBatchAbort = null;

function rebuildMaps(nodes) {
  catalogNodes = nodes;
  allowById = new Map();
  allowByAddr = new Map();
  for (const n of nodes) {
    allowById.set(n.id, n);
    allowByAddr.set(`${n.ip}:${n.port}`, n);
  }
}

async function ensureCatalogLoaded() {
  if (catalogNodes.length > 0) return catalogNodes;
  if (!catalogReadyPromise) {
    catalogReadyPromise = (async () => {
      try {
        const url = chrome.runtime.getURL('nodes_snapshot.json');
        const resp = await fetch(url);
        if (!resp.ok) {
          throw new Error(`HTTP ${resp.status}`);
        }
        const raw = await resp.json();
        const normalized = await validateAndNormalizeNodes(raw);
        rebuildMaps(normalized);
        return normalized;
      } catch (err) {
        catalogReadyPromise = null;
        throw new Error(
          `插件内置节点快照读取失败，请刷新页面或在浏览器扩展页重新启用插件后重试：${err instanceof Error ? err.message : String(err)}`
        );
      }
    })();
  }
  return catalogReadyPromise;
}

function resolveAllowedNode(input) {
  if (!input) return null;
  if (typeof input === 'string') {
    return allowById.get(input) || allowByAddr.get(input) || null;
  }
  if (typeof input === 'object') {
    if (input.id && allowById.has(input.id)) return allowById.get(input.id);
    if (input.ip && input.port) {
      const byAddr = allowByAddr.get(`${input.ip}:${input.port}`);
      if (byAddr) return byAddr;
    }
  }
  return null;
}

async function getCachedGeo(force = false) {
  const now = Date.now();
  if (!force && cachedGeo && now - cachedGeoAt < 10 * 60 * 1000) {
    return cachedGeo;
  }
  const geo = await detectUserGeo();
  cachedGeo = geo;
  cachedGeoAt = now;
  return geo;
}

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (msg?.type === 'popup_status') {
    ensureCatalogLoaded()
      .then((nodes) => sendResponse({ version: EXT_VERSION, nodeCount: nodes.length }))
      .catch(() => sendResponse({ version: EXT_VERSION, nodeCount: 0 }));
    return true;
  }
  return false;
});

chrome.runtime.onConnect.addListener((port) => {
  if (port.name !== 'speeddeck-bridge') return;

  let disconnected = false;
  const safePost = (msg) => {
    if (disconnected) return;
    try {
      port.postMessage(msg);
    } catch {
      disconnected = true;
    }
  };

  port.onDisconnect.addListener(() => {
    disconnected = true;
    if (activeSpeedAbort) {
      activeSpeedAbort.abort();
      activeSpeedAbort = null;
    }
    if (activeBatchAbort) {
      activeBatchAbort.abort();
      activeBatchAbort = null;
    }
  });

  port.onMessage.addListener(async (msg) => {
    const reqId = msg?.reqId;
    const replyOk = (data) => safePost({ type: 'rpc_response', reqId, ok: true, data });
    const replyErr = (err) =>
      safePost({
        type: 'rpc_response',
        reqId,
        ok: false,
        error: err instanceof Error ? err.message : String(err || '未知错误'),
      });

    try {
      await ensureCatalogLoaded();

      switch (msg?.action) {
        case 'ping_ext': {
          replyOk({ version: EXT_VERSION, node_count: catalogNodes.length });
          return;
        }

        case 'refresh_nodes': {
          const sources = [
            'https://speeddeck.chaji.de/dl/nodes.json',
            OFFICIAL_NODE_LIST_URL,
          ];
          let normalized = null;
          let lastErr = null;
          for (const url of sources) {
            try {
              const resp = await fetch(url, { cache: 'no-store' });
              if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
              const raw = await resp.json();
              normalized = await validateAndNormalizeNodes(raw);
              break;
            } catch (e) {
              lastErr = e;
            }
          }
          if (!normalized) {
            throw new Error(
              `拉取官方节点库失败：${lastErr instanceof Error ? lastErr.message : String(lastErr || '网络错误')}`
            );
          }
          rebuildMaps(normalized);
          replyOk({ nodes: normalized, total_nodes: normalized.length });
          return;
        }

        case 'detect_geo': {
          const geo = await getCachedGeo(Boolean(msg.payload?.force));
          replyOk(geo);
          return;
        }

        case 'auto_select': {
          const geo = await getCachedGeo(Boolean(msg.payload?.forceGeo));
          const ctrl = new AbortController();
          const res = await autoSelectBestNode({
            nodes: catalogNodes,
            geo,
            signal: ctrl.signal,
          });
          replyOk(res);
          return;
        }

        case 'start_speedtest': {
          if (activeSpeedAbort) {
            activeSpeedAbort.abort();
            activeSpeedAbort = null;
          }

          const rawCandidates = Array.isArray(msg.payload?.candidates)
            ? msg.payload.candidates
            : msg.payload?.node
              ? [msg.payload.node]
              : [];

          // Strict SSRF allowlist: ONLY official validated public nodes may ever be targeted
          const allowed = [];
          for (const item of rawCandidates) {
            const matched = resolveAllowedNode(item);
            if (matched && !allowed.some((n) => n.id === matched.id)) {
              allowed.push(matched);
            }
          }
          if (allowed.length === 0) {
            throw new Error('仅允许直连 SpeedDeck 官方节点库中已校验的公网测速节点');
          }

          const taskId = msg.payload?.task_id || crypto.randomUUID();
          const config = msg.payload?.config || {};
          const ctrl = new AbortController();
          activeSpeedAbort = ctrl;

          replyOk({ task_id: taskId });

          runDirectSpeedTest({
            taskId,
            candidates: allowed,
            config,
            signal: ctrl.signal,
            onEvent: (ev) => safePost({ type: 'realtime_event', event: ev }),
          })
            .catch((err) => {
              if (!ctrl.signal.aborted) {
                safePost({
                  type: 'realtime_event',
                  event: {
                    type: 'speed_test_error',
                    payload: {
                      task_id: taskId,
                      message: err instanceof Error ? err.message : '浏览器直连测速失败',
                    },
                  },
                });
              }
            })
            .finally(() => {
              if (activeSpeedAbort === ctrl) activeSpeedAbort = null;
            });
          return;
        }

        case 'stop_speedtest': {
          if (activeSpeedAbort) {
            activeSpeedAbort.abort();
            activeSpeedAbort = null;
          }
          replyOk({ stopped: true });
          return;
        }

        case 'start_batch_latency': {
          if (activeBatchAbort) {
            activeBatchAbort.abort();
            activeBatchAbort = null;
          }
          const reqIds = msg.payload?.node_ids;
          let targetNodes;
          if (Array.isArray(reqIds) && reqIds.length > 0) {
            targetNodes = reqIds.map((id) => resolveAllowedNode(id)).filter(Boolean);
          } else {
            targetNodes = catalogNodes.slice();
          }

          const taskId = msg.payload?.task_id || crypto.randomUUID();
          const concurrency = Number(msg.payload?.concurrency) || 24;
          const ctrl = new AbortController();
          activeBatchAbort = ctrl;

          replyOk({ task_id: taskId, total: targetNodes.length });

          runDirectBatchLatency({
            taskId,
            nodes: targetNodes,
            concurrency,
            timeoutMs: 2200,
            signal: ctrl.signal,
            onProgress: (payload) => {
              safePost({
                type: 'realtime_event',
                event: { type: 'batch_latency_progress', payload },
              });
            },
          }).finally(() => {
            if (activeBatchAbort === ctrl) activeBatchAbort = null;
          });
          return;
        }

        case 'stop_batch_latency': {
          if (activeBatchAbort) {
            activeBatchAbort.abort();
            activeBatchAbort = null;
          }
          replyOk({ stopped: true });
          return;
        }

        default:
          throw new Error(`未知指令: ${msg?.action}`);
      }
    } catch (err) {
      replyErr(err);
    }
  });
});

// Warm up official allowlist on service worker activation
ensureCatalogLoaded().catch(() => {});
