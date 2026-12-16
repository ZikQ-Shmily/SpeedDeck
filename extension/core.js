import { computeSessionToken, generateDeviceId } from './md5.js';

export const OFFICIAL_NODE_LIST_URL =
  'https://raw.githubusercontent.com/ZikQ-Shmily/speedtaier-ios/main/serverlist_decrypted.json';

const BOUNDARY = '00content0boundary00';

const PROVINCE_EN_MAP = {
  beijing: '北京',
  tianjin: '天津',
  shanghai: '上海',
  chongqing: '重庆',
  hebei: '河北',
  shanxi: '山西',
  liaoning: '辽宁',
  jilin: '吉林',
  heilongjiang: '黑龙江',
  jiangsu: '江苏',
  zhejiang: '浙江',
  anhui: '安徽',
  fujian: '福建',
  jiangxi: '江西',
  shandong: '山东',
  henan: '河南',
  hubei: '湖北',
  hunan: '湖南',
  guangdong: '广东',
  hainan: '海南',
  sichuan: '四川',
  guizhou: '贵州',
  yunnan: '云南',
  shaanxi: '陕西',
  gansu: '甘肃',
  qinghai: '青海',
  neimenggu: '内蒙古',
  'inner mongolia': '内蒙古',
  guangxi: '广西',
  xizang: '西藏',
  tibet: '西藏',
  ningxia: '宁夏',
  xinjiang: '新疆',
};

export function isAllowedPublicIp(ip) {
  if (typeof ip !== 'string') return false;
  const s = ip.trim();
  // IPv4 validation
  const parts = s.split('.');
  if (parts.length === 4) {
    const nums = parts.map((p) => (/^\d+$/.test(p) ? Number(p) : -1));
    if (nums.some((n) => n < 0 || n > 255)) return false;
    const [a, b, c] = nums;
    if (a === 0 || a === 10 || a === 127) return false;
    if (a === 100 && b >= 64 && b <= 127) return false; // CGNAT
    if (a === 169 && b === 254) return false; // link-local
    if (a === 172 && b >= 16 && b <= 31) return false; // RFC1918
    if (a === 192 && b === 168) return false; // RFC1918
    if (a === 192 && b === 0 && (c === 0 || c === 2)) return false;
    if (a === 198 && (b === 18 || b === 19)) return false;
    if (a === 198 && b === 51 && c === 100) return false;
    if (a === 203 && b === 0 && c === 113) return false;
    if (a >= 224) return false; // multicast / reserved
    return true;
  }
  // Basic IPv6 public check
  if (s.includes(':')) {
    const low = s.toLowerCase();
    if (
      low === '::' ||
      low === '::1' ||
      low.startsWith('fe8') ||
      low.startsWith('fe9') ||
      low.startsWith('fea') ||
      low.startsWith('feb') ||
      low.startsWith('fc') ||
      low.startsWith('fd') ||
      low.startsWith('ff')
    ) {
      return false;
    }
    return /^[0-9a-f:]+$/i.test(s);
  }
  return false;
}

export function formatHostPort(ip, port) {
  return ip.includes(':') ? `[${ip}]:${port}` : `${ip}:${port}`;
}

export async function makeNodeId(ip, port) {
  const bytes = new TextEncoder().encode(`${ip}:${port}`);
  const hashBuf = await crypto.subtle.digest('SHA-256', bytes);
  const hashArr = new Uint8Array(hashBuf);
  let hex = '';
  for (let i = 0; i < 6; i++) {
    hex += hashArr[i].toString(16).padStart(2, '0');
  }
  return `sd_${hex}`;
}

export async function validateAndNormalizeNodes(rawList) {
  if (!Array.isArray(rawList) || rawList.length < 20) {
    throw new Error('节点库格式无效或节点数过少');
  }
  const seen = new Set();
  const nodes = [];
  for (const row of rawList) {
    if (!row || typeof row !== 'object') continue;
    const ip = String(row.ip || '').trim();
    const port = Number(row.port);
    const name = String(row.name || '').trim();
    const province = String(row.p || row.province || '').trim();
    const city = String(row.c || row.city || '').trim();
    const isp = String(row.o || row.isp || '').trim();
    if (!ip || !Number.isInteger(port) || port < 1 || port > 65535 || !name) continue;
    if (!isAllowedPublicIp(ip)) continue;
    const key = `${ip}:${port}`;
    if (seen.has(key)) continue;
    seen.add(key);
    const id = await makeNodeId(ip, port);
    nodes.push({ id, ip, port, name, province, city, isp });
  }
  if (nodes.length < 20) {
    throw new Error(`有效公网节点数量异常 (${nodes.length})`);
  }
  return nodes;
}

export function normalizeProvince(raw) {
  if (!raw) return '';
  let s = String(raw).trim();
  const lower = s.toLowerCase().replace(/\s+province$/, '').trim();
  if (PROVINCE_EN_MAP[lower]) return PROVINCE_EN_MAP[lower];
  s = s
    .replace(/维吾尔自治区|壮族自治区|回族自治区|自治区|特别行政区|省|市$/g, '')
    .trim();
  return s;
}

export function normalizeCity(raw) {
  if (!raw) return '';
  return String(raw)
    .trim()
    .replace(/市|地区|自治州$/g, '')
    .trim();
}

const ASN_ISP_MAP = {
  4134: '电信',
  4809: '电信',
  4811: '电信',
  4812: '电信',
  4813: '电信',
  4816: '电信',
  4835: '电信',
  17638: '电信',
  134774: '电信',
  4837: '联通',
  9929: '联通',
  4808: '联通',
  17621: '联通',
  17622: '联通',
  17623: '联通',
  17633: '联通',
  17816: '联通',
  9808: '移动',
  9394: '移动',
  24400: '移动',
  24547: '移动',
  56040: '移动',
  56041: '移动',
  56042: '移动',
  56044: '移动',
  56046: '移动',
  56047: '移动',
  56048: '移动',
  7641: '广电网',
  139743: '广电网',
  4538: '教育网',
  24355: '教育网',
};

export function normalizeIsp(raw, asn = null) {
  const s = String(raw || '').toLowerCase();
  if (
    s.includes('电信') ||
    s.includes('telecom') ||
    s.includes('chinanet') ||
    s.includes('ctcc') ||
    s.includes('chinatelecom') ||
    s.includes('as4134') ||
    s.includes('as4809') ||
    s.includes('as4812')
  ) {
    return '电信';
  }
  if (
    s.includes('联通') ||
    s.includes('网通') ||
    s.includes('unicom') ||
    s.includes('china169') ||
    s.includes('chinaunicom') ||
    s.includes('cnc') ||
    s.includes('cucc') ||
    s.includes('cuii') ||
    s.includes('as4837') ||
    s.includes('as9929')
  ) {
    return '联通';
  }
  if (
    s.includes('移动') ||
    s.includes('mobile') ||
    s.includes('cmcc') ||
    s.includes('cmnet') ||
    s.includes('chinamobile') ||
    s.includes('铁通') ||
    s.includes('tietong') ||
    s.includes('as9808') ||
    s.includes('as5604')
  ) {
    return '移动';
  }
  if (s.includes('广电') || s.includes('broadcast') || s.includes('cbn')) return '广电网';
  if (s.includes('教育') || s.includes('cernet') || s.includes('education') || s.includes('as4538')) {
    return '教育网';
  }
  const numAsn = Number(asn);
  if (Number.isInteger(numAsn) && ASN_ISP_MAP[numAsn]) {
    return ASN_ISP_MAP[numAsn];
  }
  return '';
}

export function rankAutoCandidates(nodes, geo, maxCount = 28) {
  const prov = normalizeProvince(geo?.province || '');
  const city = normalizeCity(geo?.city || '');
  const isp = normalizeIsp(geo?.isp || '');

  const picked = [];
  const seen = new Set();
  const sortPreferHttp = (list) =>
    list.slice().sort((a, b) => (a.port === 65499 ? 0 : 1) - (b.port === 65499 ? 0 : 1));
  const addCapped = (list, cap) => {
    let added = 0;
    for (const n of sortPreferHttp(list)) {
      if (picked.length >= maxCount || added >= cap) break;
      if (seen.has(n.id)) continue;
      seen.add(n.id);
      picked.push(n);
      added += 1;
    }
  };

  // Tier 1: Same city + same ISP (up to 6)
  if (city && isp) {
    addCapped(nodes.filter((n) => n.city === city && n.isp === isp), 6);
  }
  // Tier 2: Same province + same ISP (up to 6)
  if (prov && isp) {
    addCapped(nodes.filter((n) => n.province === prov && n.isp === isp), 6);
  }
  // Tier 3: Same province any ISP (up to 5)
  if (prov) {
    addCapped(nodes.filter((n) => n.province === prov), 5);
  }
  // Tier 4: Same ISP across major provinces (guarantees fast fallback if local province is busy)
  const majorProvs = [
    '广东', '浙江', '上海', '江苏', '福建', '北京', '湖北', '四川',
    '山东', '河南', '天津', '江西', '湖南', '广西', '海南', '云南', '辽宁',
  ];
  if (isp) {
    for (const mp of majorProvs) {
      if (picked.length >= maxCount) break;
      addCapped(nodes.filter((n) => n.province === mp && n.isp === isp), 1);
    }
  }
  // Tier 5: Diverse major-province fallback
  for (const mp of majorProvs) {
    if (picked.length >= maxCount) break;
    addCapped(nodes.filter((n) => n.province === mp), 1);
  }
  addCapped(nodes, maxCount);
  return picked.slice(0, maxCount);
}

/**
 * Automatically selects the lowest-latency REACHABLE & SESSION-READY official node
 * matched to the user's detected province/city/ISP.
 */
export async function autoSelectBestNode({ nodes, geo, signal = null, fetchFn = fetch }) {
  const candidates = rankAutoCandidates(nodes, geo, 28);
  const probes = await Promise.all(
    candidates.map(async (node) => {
      const probe = await probeNodeHttpRtt(node, 1800, signal, fetchFn);
      return { node, probe };
    })
  );

  const reachable = probes
    .filter((x) => x.probe.status === 'ok' && x.probe.latency_ms != null)
    .sort((a, b) => a.probe.latency_ms - b.probe.latency_ms);

  if (reachable.length === 0) {
    return {
      geo,
      best_node: candidates[0] || null,
      best_latency_ms: null,
      candidates: candidates.slice(0, 12),
      probes: probes.map((x) => x.probe),
    };
  }

  // Strongly prefer same-ISP / same-province / same-city node within fastest + 80ms
  const prov = normalizeProvince(geo?.province || '');
  const city = normalizeCity(geo?.city || '');
  const isp = normalizeIsp(geo?.isp || '');
  const fastestMs = reachable[0].probe.latency_ms;
  reachable.sort((a, b) => {
    const score = (item) => {
      if (item.probe.latency_ms > fastestMs + 80) {
        return item.probe.latency_ms + 80;
      }
      let bonus = 0;
      if (isp && item.node.isp === isp) bonus -= 25;
      if (prov && item.node.province === prov) bonus -= 10;
      if (city && item.node.city === city) bonus -= 6;
      return item.probe.latency_ms + bonus;
    };
    return score(a) - score(b);
  });

  const winner = reachable[0];
  return {
    geo,
    best_node: winner.node,
    best_latency_ms: winner.probe.latency_ms,
    candidates: reachable.map((x) => x.node).slice(0, 12),
    probes: probes.map((x) => x.probe),
  };
}

export class SlidingWindowRate {
  constructor(windowSecs = 1.0) {
    this.points = [];
    this.windowSecs = windowSecs;
  }

  record(elapsedSecs, cumulativeBytes) {
    this.points.push({ t: elapsedSecs, bytes: cumulativeBytes });
    const cutoff = elapsedSecs - this.windowSecs;
    while (this.points.length > 2 && this.points[1].t < cutoff) {
      this.points.shift();
    }
  }

  currentMbps() {
    if (this.points.length < 2) return 0;
    const oldest = this.points[0];
    const newest = this.points[this.points.length - 1];
    const dt = newest.t - oldest.t;
    if (dt < 0.05) return 0;
    const dBytes = Math.max(0, newest.bytes - oldest.bytes);
    return (dBytes * 8) / (dt * 1_000_000);
  }
}

export function computeLatencyStats(samplesMs, sent, failed) {
  const succeeded = samplesMs.length;
  const tcpFailRatePct = sent > 0 ? (failed / sent) * 100 : 0;
  if (succeeded === 0) {
    return {
      avg_ms: null,
      min_ms: null,
      max_ms: null,
      jitter_ms: null,
      sent,
      succeeded: 0,
      failed,
      tcp_fail_rate_pct: Number(tcpFailRatePct.toFixed(2)),
      icmp_loss_pct: null,
      probe_method: 'http_rtt',
      samples_ms: [],
    };
  }
  let sum = 0;
  let minVal = samplesMs[0];
  let maxVal = samplesMs[0];
  for (const s of samplesMs) {
    sum += s;
    if (s < minVal) minVal = s;
    if (s > maxVal) maxVal = s;
  }
  let jitter = 0;
  if (succeeded > 1) {
    let diff = 0;
    for (let i = 1; i < succeeded; i++) {
      diff += Math.abs(samplesMs[i] - samplesMs[i - 1]);
    }
    jitter = diff / (succeeded - 1);
  }
  return {
    avg_ms: Number((sum / succeeded).toFixed(2)),
    min_ms: Number(minVal.toFixed(2)),
    max_ms: Number(maxVal.toFixed(2)),
    jitter_ms: Number(jitter.toFixed(2)),
    sent,
    succeeded,
    failed,
    tcp_fail_rate_pct: Number(tcpFailRatePct.toFixed(2)),
    icmp_loss_pct: null,
    probe_method: 'http_rtt',
    samples_ms: samplesMs.map((v) => Number(v.toFixed(2))),
  };
}

function sleep(ms, signal) {
  return new Promise((resolve) => {
    if (signal?.aborted) {
      resolve();
      return;
    }
    const timer = setTimeout(() => {
      signal?.removeEventListener('abort', onAbort);
      resolve();
    }, ms);
    const onAbort = () => {
      clearTimeout(timer);
      resolve();
    };
    signal?.addEventListener('abort', onAbort, { once: true });
  });
}

async function fetchWithTimeout(url, init, timeoutMs, parentSignal, fetchFn = fetch) {
  const ctrl = new AbortController();
  const onParentAbort = () => ctrl.abort();
  if (parentSignal) {
    if (parentSignal.aborted) {
      ctrl.abort();
    } else {
      parentSignal.addEventListener('abort', onParentAbort, { once: true });
    }
  }
  const timer = setTimeout(() => ctrl.abort(), timeoutMs);
  try {
    return await fetchFn(url, { ...init, signal: ctrl.signal });
  } finally {
    clearTimeout(timer);
    parentSignal?.removeEventListener('abort', onParentAbort);
  }
}

export function parseMyIpIpipNet(text) {
  const s = String(text || '').trim();
  const ipMatch = s.match(/IP[：:]\s*([0-9a-fA-F.:]+)/);
  const locMatch = s.match(/来自于[：:]\s*(.+)$/);
  if (!locMatch) return null;
  const parts = locMatch[1].trim().split(/\s+/).filter(Boolean);
  if (!parts.length) return null;

  let province = '';
  let city = '';
  let rawIsp = '';
  if (parts[0] === '中国') {
    province = normalizeProvince(parts[1] || '');
    if (parts.length === 3 && normalizeIsp(parts[2])) {
      city = province;
      rawIsp = parts[2];
    } else {
      city = normalizeCity(parts[2] || '');
      rawIsp = parts.slice(3).join(' ');
    }
  } else {
    province = normalizeProvince(parts[0] || '');
    city = normalizeCity(parts[1] || '');
    rawIsp = parts.slice(2).join(' ');
  }

  const isp = normalizeIsp(rawIsp);
  if (!province && !city && !isp) return null;
  return {
    ip: ipMatch ? ipMatch[1].trim() : '',
    province,
    city,
    isp,
    raw_isp: rawIsp,
    source: 'myip.ipip.net',
  };
}

export async function detectUserGeo(fetchFn = fetch) {
  // 1. myip.ipip.net (CN domestic HTTPS — bypasses split-tunnel proxies to return real local ISP)
  try {
    const resp = await fetchWithTimeout(
      'https://myip.ipip.net/',
      { cache: 'no-store' },
      3000,
      null,
      fetchFn
    );
    if (resp.ok) {
      const parsed = parseMyIpIpipNet(await resp.text());
      if (parsed) return parsed;
    }
  } catch {
    // try next fallback
  }

  // 2. cip.cc plain text fallback (CN domestic)
  try {
    const resp = await fetchWithTimeout(
      'https://cip.cc/',
      { cache: 'no-store', headers: { Accept: 'text/plain' } },
      3000,
      null,
      fetchFn
    );
    if (resp.ok) {
      const text = await resp.text();
      let ip = '';
      let province = '';
      let city = '';
      let rawIsp = '';
      for (const rawLine of text.split('\n')) {
        const line = rawLine.trim();
        if (line.startsWith('IP')) {
          ip = line.replace(/^IP\s*:\s*/, '').trim();
        } else if (line.startsWith('地址')) {
          const parts = line
            .replace(/^地址\s*:\s*/, '')
            .trim()
            .split(/\s+/);
          if (parts.length >= 2) {
            province = normalizeProvince(parts[parts.length - 2]);
            city = normalizeCity(parts[parts.length - 1]);
          }
        } else if (line.startsWith('运营商')) {
          rawIsp = line.replace(/^运营商\s*:\s*/, '').trim();
        }
      }
      if (ip || province) {
        return {
          ip,
          province,
          city,
          isp: normalizeIsp(rawIsp),
          raw_isp: rawIsp,
          source: 'cip.cc',
        };
      }
    }
  } catch {
    // try next fallback
  }

  // 3. ip-api.com (international fallback)
  try {
    const resp = await fetchWithTimeout(
      'http://ip-api.com/json/?lang=zh-CN',
      { cache: 'no-store' },
      3500,
      null,
      fetchFn
    );
    if (resp.ok) {
      const data = await resp.json();
      if (data && (data.status === 'success' || data.query)) {
        const combined = [data.isp, data.org, data.as].filter(Boolean).join(' ');
        const rawIsp = data.isp || data.org || '';
        return {
          ip: data.query || '',
          province: normalizeProvince(data.regionName || ''),
          city: normalizeCity(data.city || ''),
          isp: normalizeIsp(combined),
          raw_isp: rawIsp,
          source: 'ip-api',
        };
      }
    }
  } catch {
    // try next fallback
  }

  // 4. ipwho.is (HTTPS international fallback — combines isp + org + domain + ASN)
  try {
    const resp = await fetchWithTimeout(
      'https://ipwho.is/?lang=zh-CN',
      { cache: 'no-store' },
      3500,
      null,
      fetchFn
    );
    if (resp.ok) {
      const data = await resp.json();
      if (data && data.success) {
        const conn = data.connection || {};
        const combined = [conn.isp, conn.org, conn.domain].filter(Boolean).join(' ');
        const rawIsp = conn.org || conn.isp || '';
        return {
          ip: data.ip || '',
          province: normalizeProvince(data.region || ''),
          city: normalizeCity(data.city || ''),
          isp: normalizeIsp(combined, conn.asn),
          raw_isp: rawIsp,
          source: 'ipwho.is',
        };
      }
    }
  } catch {
    // ignore
  }

  return { ip: '', province: '', city: '', isp: '', raw_isp: '', source: 'unavailable' };
}

export async function probeNodeHttpRtt(node, timeoutMs = 2000, signal = null, fetchFn = fetch) {
  const hp = formatHostPort(node.ip, node.port);
  // Hit root path so we measure pure HTTP RTT without touching /speed/dovalid session rate-limits
  const url = `http://${hp}/?_=${Date.now()}_${Math.random().toString(16).slice(2, 6)}`;
  const t0 = performance.now();
  try {
    const resp = await fetchWithTimeout(url, { method: 'GET', cache: 'no-store' }, timeoutMs, signal, fetchFn);
    const rtt = performance.now() - t0;
    try {
      await resp.body?.cancel();
    } catch {
      // ignore cancel errors
    }
    return {
      node_id: node.id,
      status: 'ok',
      latency_ms: Number(rtt.toFixed(2)),
      error: null,
    };
  } catch (err) {
    if (signal?.aborted) {
      return { node_id: node.id, status: 'cancelled', latency_ms: null, error: '已取消' };
    }
    const isAbort = err && err.name === 'AbortError';
    return {
      node_id: node.id,
      status: isAbort ? 'timeout' : 'failed',
      latency_ms: null,
      error: isAbort ? '连接超时' : (err?.message || '连接失败'),
    };
  }
}

/**
 * Finite-concurrency batch latency probe directly from the browser extension
 * across all supplied nodes.
 */
export async function runDirectBatchLatency({
  taskId,
  nodes,
  concurrency = 24,
  timeoutMs = 2200,
  signal,
  onProgress,
  fetchFn = fetch,
}) {
  const total = nodes.length;
  const startMs = performance.now();
  let completed = 0;
  let available = 0;
  let timeoutCount = 0;
  let failedCount = 0;
  let cancelledCount = 0;
  let cursor = 0;

  if (total === 0) {
    onProgress({
      task_id: taskId,
      total: 0,
      completed: 0,
      available: 0,
      timeout_count: 0,
      failed_count: 0,
      cancelled_count: 0,
      remaining: 0,
      latest: null,
      finished: true,
      was_cancelled: false,
      elapsed_ms: 0,
    });
    return [];
  }

  const results = [];
  const workerCount = Math.max(1, Math.min(concurrency, 64, total));

  const worker = async () => {
    while (true) {
      if (signal?.aborted) break;
      const idx = cursor++;
      if (idx >= total) break;
      const node = nodes[idx];
      const res = await probeNodeHttpRtt(node, timeoutMs, signal, fetchFn);
      if (signal?.aborted && res.status === 'cancelled') {
        cancelledCount += 1;
        break;
      }
      results.push(res);
      completed += 1;
      if (res.status === 'ok') available += 1;
      else if (res.status === 'timeout') timeoutCount += 1;
      else if (res.status === 'cancelled') cancelledCount += 1;
      else failedCount += 1;

      onProgress({
        task_id: taskId,
        total,
        completed,
        available,
        timeout_count: timeoutCount,
        failed_count: failedCount,
        cancelled_count: cancelledCount,
        remaining: Math.max(0, total - completed),
        latest: res,
        finished: false,
        was_cancelled: false,
        elapsed_ms: Math.round(performance.now() - startMs),
      });
    }
  };

  await Promise.all(Array.from({ length: workerCount }, () => worker()));

  const wasCancelled = Boolean(signal?.aborted);
  if (wasCancelled) {
    const remainingUnprobed = Math.max(0, total - completed);
    cancelledCount += remainingUnprobed;
  }

  onProgress({
    task_id: taskId,
    total,
    completed,
    available,
    timeout_count: timeoutCount,
    failed_count: failedCount,
    cancelled_count: cancelledCount,
    remaining: Math.max(0, total - completed),
    latest: null,
    finished: true,
    was_cancelled: wasCancelled,
    elapsed_ms: Math.round(performance.now() - startMs),
  });

  return results;
}

export async function openDirectSession(node, config, signal, fetchFn = fetch) {
  const hp = formatHostPort(node.ip, node.port);
  const timeoutMs = Math.max(2000, Math.min((config.connect_timeout_secs || 5) * 1000, 15000));
  const bw = Math.max(10, Math.min(config.bandwidth_hint_mbps || 200, 10000));
  const deviceId = generateDeviceId();
  const ts = Math.floor(Date.now() / 1000);
  const token = computeSessionToken(deviceId, ts, bw);

  const tryToken = async (tok) => {
    const url = `http://${hp}/speed/dovalid?key=&flag=true&bandwidth=${bw}&model=Android&imei=${deviceId}&time=${ts}&app=globalspeed&token=${tok}&pkg=com.cnspeedtest.globalspeed`;
    let resp;
    try {
      resp = await fetchWithTimeout(url, { method: 'GET', cache: 'no-store' }, timeoutMs, signal, fetchFn);
    } catch (err) {
      if (signal?.aborted) throw err;
      const isTimeout = err?.name === 'AbortError';
      throw new Error(
        isTimeout
          ? `连接节点 ${node.name} (${hp}) 超时`
          : `无法直连节点 ${node.name} (${hp})：连接失败或被拦截，请重试或切换节点`
      );
    }
    if (!resp.ok) {
      throw new Error(`会话接口返回 HTTP ${resp.status}`);
    }
    const text = (await resp.text()).trim();
    if (text.startsWith('1-') && text.length > 2) {
      return text.slice(2);
    }
    if (text.startsWith('-1')) throw new Error('节点繁忙或服务暂不可用 (dovalid: -1)');
    if (text.startsWith('0')) throw new Error('节点拒绝会话鉴权 (dovalid: 0)');
    if (text.startsWith('2')) throw new Error('节点当前排队繁忙 (dovalid: 2)');
    throw new Error(`会话响应异常: ${text.slice(0, 80)}`);
  };

  try {
    return await tryToken(token);
  } catch (firstErr) {
    if (signal?.aborted) throw firstErr;
    try {
      return await tryToken('');
    } catch {
      throw firstErr;
    }
  }
}

export async function closeDirectSession(node, sessionKey, fetchFn = fetch) {
  if (!node || !sessionKey) return;
  const hp = formatHostPort(node.ip, node.port);
  try {
    await fetchWithTimeout(
      `http://${hp}/speed/dovalid?key=${encodeURIComponent(sessionKey)}`,
      { method: 'POST', cache: 'no-store' },
      2500,
      null,
      fetchFn
    );
  } catch {
    // best-effort session release
  }
}

let cachedUploadBuf = null;
function getUploadRandomBytes() {
  if (cachedUploadBuf) return cachedUploadBuf;
  const size = 2 * 1024 * 1024;
  const buf = new Uint8Array(size);
  const step = 65_536;
  for (let off = 0; off < size; off += step) {
    crypto.getRandomValues(buf.subarray(off, Math.min(off + step, size)));
  }
  cachedUploadBuf = buf;
  return buf;
}

function buildMultipartChunk(randomSlice, workerIdx, seq) {
  const encoder = new TextEncoder();
  const prefix = encoder.encode(
    `--${BOUNDARY}\r\nContent-Disposition: form-data; name="upload";filename="SPEED_${Date.now()}_${workerIdx}_${seq}"\r\n\r\n`
  );
  const suffix = encoder.encode(`\r\n--${BOUNDARY}--\r\n`);
  const body = new Uint8Array(prefix.byteLength + randomSlice.byteLength + suffix.byteLength);
  body.set(prefix, 0);
  body.set(randomSlice, prefix.byteLength);
  body.set(suffix, prefix.byteLength + randomSlice.byteLength);
  return body;
}

export async function runDirectSpeedTest({
  taskId,
  candidates,
  config,
  signal,
  onEvent,
  fetchFn = fetch,
}) {
  if (!Array.isArray(candidates) || candidates.length === 0) {
    throw new Error('没有可用的官方测速节点');
  }

  const testStartMs = performance.now();
  const samples = [];
  let activeNode = candidates[0];
  let sessionKey = null;
  let downloadAvgMbps = 0;
  let downloadPeakMbps = 0;
  let uploadAvgMbps = 0;
  let uploadPeakMbps = 0;
  let bytesDownloaded = 0;
  let bytesUploaded = 0;
  let latency = computeLatencyStats([], 0, 0);

  const emitProgress = (phase, progressPct, currentMbps, sample = null, message = null) => {
    onEvent({
      type: 'speed_test_progress',
      payload: {
        task_id: taskId,
        node: activeNode,
        phase,
        progress_pct: Number(Math.min(100, Math.max(0, progressPct)).toFixed(1)),
        current_mbps: Number(Math.max(0, currentMbps).toFixed(2)),
        download_avg_mbps: Number(downloadAvgMbps.toFixed(2)),
        download_peak_mbps: Number(downloadPeakMbps.toFixed(2)),
        upload_avg_mbps: Number(uploadAvgMbps.toFixed(2)),
        upload_peak_mbps: Number(uploadPeakMbps.toFixed(2)),
        latency: latency.sent > 0 ? latency : null,
        sample,
        bytes_downloaded: bytesDownloaded,
        bytes_uploaded: bytesUploaded,
        message,
      },
    });
  };

  try {
    // 1. Open direct session (with automatic failover across candidates!)
    let lastOpenErr = null;
    for (let idx = 0; idx < candidates.length; idx++) {
      if (signal.aborted) break;
      activeNode = candidates[idx];
      emitProgress(
        'preparing',
        4,
        0,
        null,
        idx === 0
          ? `正在直连 ${activeNode.name} 建立测速会话...`
          : `节点切换：正在尝试备用节点 ${activeNode.name}...`
      );
      try {
        sessionKey = await openDirectSession(activeNode, config, signal, fetchFn);
        break;
      } catch (err) {
        lastOpenErr = err;
        if (signal.aborted) break;
      }
    }

    if (signal.aborted) {
      emitProgress('cancelled', 0, 0, null, '测速已停止');
      return null;
    }
    if (!sessionKey) {
      throw lastOpenErr || new Error('所有候选节点均无法建立会话，请尝试切换节点');
    }

    const hp = formatHostPort(activeNode.ip, activeNode.port);

    // 2. Direct Latency Phase (Browser -> Official Node)
    const pingCount = Math.max(1, Math.min(config.latency_count || 6, 20));
    const rttSamples = [];
    let pingFailed = 0;
    emitProgress('latency', 8, 0, null, `正在直连测量 ${activeNode.name} 延迟...`);

    for (let i = 0; i < pingCount; i++) {
      if (signal.aborted) break;
      const probe = await probeNodeHttpRtt(activeNode, 3000, signal, fetchFn);
      if (probe.status === 'ok' && probe.latency_ms != null) {
        rttSamples.push(probe.latency_ms);
      } else if (!signal.aborted) {
        pingFailed += 1;
      }
      latency = computeLatencyStats(rttSamples, i + 1, pingFailed);
      emitProgress('latency', 8 + ((i + 1) / pingCount) * 12, 0);
      if (i + 1 < pingCount && !signal.aborted) {
        await sleep(70, signal);
      }
    }

    if (signal.aborted) {
      emitProgress('cancelled', 0, 0, null, '测速已停止');
      return null;
    }

    const warmupSecs = Math.max(0, Math.min(config.warmup_secs ?? 2, 15));
    const measureSecs = Math.max(1, Math.min(config.duration_secs ?? 8, 60));
    const totalPhaseSecs = warmupSecs + measureSecs;
    const mode = config.mode || 'full';

    // 3. Direct Download Phase
    if (mode === 'full' || mode === 'download_only') {
      const dlStartPct = 20;
      const dlSpanPct = mode === 'full' ? 40 : 78;
      const threads = Math.max(1, Math.min(config.download_threads || 6, 6));
      const phaseAbort = new AbortController();
      const onRootAbort = () => phaseAbort.abort();
      signal.addEventListener('abort', onRootAbort, { once: true });

      let totalBytes = 0;
      let lastErr = null;
      const win = new SlidingWindowRate(1.0);
      const phaseStart = performance.now();
      let warmupDone = warmupSecs <= 0;
      let warmupAnchorSec = 0;
      let warmupAnchorBytes = 0;
      let avg = 0;
      let peak = 0;

      const workers = Array.from({ length: threads }, (_, workerIdx) =>
        (async () => {
          let seq = 0;
          while (!phaseAbort.signal.aborted) {
            try {
              const url = `http://${hp}/speed/File(1G).dl?r=${Math.floor(Date.now() / 1000)}_${workerIdx}_${seq++}&key=${encodeURIComponent(sessionKey)}`;
              const resp = await fetchFn(url, { signal: phaseAbort.signal, cache: 'no-store' });
              if (!resp.ok || !resp.body) {
                if (resp.status === 403) {
                  throw new Error(
                    '下载返回 HTTP 403：系统 HTTP 代理（即使在分流模式）剥离了 Connection 头导致官方节点拒绝；请改用 TUN 模式、临时关闭系统代理，或使用 SpeedDeck 桌面客户端 / CLI'
                  );
                }
                throw new Error(`下载返回 HTTP ${resp.status}`);
              }
              const reader = resp.body.getReader();
              while (!phaseAbort.signal.aborted) {
                const { done, value } = await reader.read();
                if (done) break;
                if (value) totalBytes += value.byteLength;
              }
              try {
                await reader.cancel();
              } catch {
                // ignore
              }
            } catch (err) {
              if (phaseAbort.signal.aborted) break;
              lastErr = err;
              await sleep(120, phaseAbort.signal);
            }
          }
        })()
      );

      while (!phaseAbort.signal.aborted) {
        await sleep(250, phaseAbort.signal);
        if (phaseAbort.signal.aborted) break;
        const elapsed = (performance.now() - phaseStart) / 1000;
        win.record(elapsed, totalBytes);
        const instantMbps = win.currentMbps();
        const isWarmup = elapsed < warmupSecs;
        if (isWarmup) {
          warmupAnchorSec = elapsed;
          warmupAnchorBytes = totalBytes;
        } else {
          if (!warmupDone) {
            warmupDone = true;
            if (warmupAnchorSec === 0) {
              warmupAnchorSec = Math.min(elapsed, warmupSecs);
              warmupAnchorBytes = totalBytes;
            }
          }
          const mSecs = elapsed - warmupAnchorSec;
          const mBytes = Math.max(0, totalBytes - warmupAnchorBytes);
          if (mSecs >= 0.08) {
            avg = (mBytes * 8) / (mSecs * 1_000_000);
            if (instantMbps > peak) peak = instantMbps;
          }
        }
        bytesDownloaded = totalBytes;
        if (!isWarmup) {
          downloadAvgMbps = avg;
          downloadPeakMbps = peak;
        }
        const sample = {
          phase: 'download',
          elapsed_secs: Number(elapsed.toFixed(2)),
          instant_mbps: Number(instantMbps.toFixed(2)),
          avg_mbps: Number((isWarmup ? instantMbps : avg).toFixed(2)),
          bytes: totalBytes,
          is_warmup: isWarmup,
        };
        samples.push(sample);
        emitProgress('download', dlStartPct + Math.min(1, elapsed / totalPhaseSecs) * dlSpanPct, instantMbps, sample);
        if (elapsed >= totalPhaseSecs) break;
      }

      // Snapshot before aborting workers to preserve steady-state measurement
      const finalElapsed = Math.max(0.05, (performance.now() - phaseStart) / 1000);
      const mSecs = finalElapsed - warmupAnchorSec;
      const mBytes = Math.max(0, totalBytes - warmupAnchorBytes);
      downloadAvgMbps =
        mSecs >= 0.1 && mBytes > 0
          ? (mBytes * 8) / (mSecs * 1_000_000)
          : (totalBytes * 8) / (finalElapsed * 1_000_000);
      downloadPeakMbps = Math.max(peak, downloadAvgMbps);
      bytesDownloaded = totalBytes;

      phaseAbort.abort();
      signal.removeEventListener('abort', onRootAbort);
      await Promise.allSettled(workers);

      if (signal.aborted) {
        emitProgress('cancelled', 0, 0, null, '测速已停止');
        return null;
      }
      if (bytesDownloaded === 0 && lastErr) {
        throw lastErr;
      }
    }

    // 4. Direct Upload Phase (Browser -> Official Node, adaptive 512KiB-2MiB multipart POST)
    if (mode === 'full' || mode === 'upload_only') {
      const ulStartPct = mode === 'full' ? 60 : 20;
      const ulSpanPct = mode === 'full' ? 38 : 78;
      const threads = Math.max(1, Math.min(config.upload_threads || 4, 4));
      const phaseAbort = new AbortController();
      const onRootAbort = () => phaseAbort.abort();
      signal.addEventListener('abort', onRootAbort, { once: true });

      const randBuf = getUploadRandomBytes();
      const MIN_CHUNK = 256 * 1024;
      const MAX_CHUNK = randBuf.byteLength;
      let totalBytes = 0;
      let lastErr = null;
      const win = new SlidingWindowRate(1.0);
      const phaseStart = performance.now();
      let warmupDone = warmupSecs <= 0;
      let warmupAnchorSec = 0;
      let warmupAnchorBytes = 0;
      let avg = 0;
      let peak = 0;

      const workers = Array.from({ length: threads }, (_, workerIdx) =>
        (async () => {
          let seq = 0;
          let chunkSize = 512 * 1024;
          while (!phaseAbort.signal.aborted) {
            try {
              const body = buildMultipartChunk(randBuf.subarray(0, chunkSize), workerIdx, seq++);
              const t0 = performance.now();
              const resp = await fetchFn(`http://${hp}/speed/doAnalsLoad.do`, {
                method: 'POST',
                headers: {
                  Key: sessionKey,
                  'Content-Type': `multipart/form-data;boundary=${BOUNDARY}`,
                  'Cache-Control': 'no-cache',
                },
                body,
                signal: phaseAbort.signal,
                cache: 'no-store',
              });
              if (!resp.ok) {
                throw new Error(`上传返回 HTTP ${resp.status}`);
              }
              try {
                await resp.body?.cancel();
              } catch {
                // ignore
              }
              totalBytes += body.byteLength;
              const dtMs = performance.now() - t0;
              if (dtMs < 130 && chunkSize < MAX_CHUNK) {
                chunkSize = Math.min(MAX_CHUNK, chunkSize * 2);
              } else if (dtMs > 500 && chunkSize > MIN_CHUNK) {
                chunkSize = Math.max(MIN_CHUNK, Math.floor(chunkSize / 2));
              }
            } catch (err) {
              if (phaseAbort.signal.aborted) break;
              lastErr = err;
              await sleep(120, phaseAbort.signal);
            }
          }
        })()
      );

      while (!phaseAbort.signal.aborted) {
        await sleep(250, phaseAbort.signal);
        if (phaseAbort.signal.aborted) break;
        const elapsed = (performance.now() - phaseStart) / 1000;
        win.record(elapsed, totalBytes);
        const instantMbps = win.currentMbps();
        const isWarmup = elapsed < warmupSecs;
        if (isWarmup) {
          warmupAnchorSec = elapsed;
          warmupAnchorBytes = totalBytes;
        } else {
          if (!warmupDone) {
            warmupDone = true;
            if (warmupAnchorSec === 0) {
              warmupAnchorSec = Math.min(elapsed, warmupSecs);
              warmupAnchorBytes = totalBytes;
            }
          }
          const mSecs = elapsed - warmupAnchorSec;
          const mBytes = Math.max(0, totalBytes - warmupAnchorBytes);
          if (mSecs >= 0.08) {
            avg = (mBytes * 8) / (mSecs * 1_000_000);
            if (instantMbps > peak) peak = instantMbps;
          }
        }
        bytesUploaded = totalBytes;
        if (!isWarmup) {
          uploadAvgMbps = avg;
          uploadPeakMbps = peak;
        }
        const sample = {
          phase: 'upload',
          elapsed_secs: Number(elapsed.toFixed(2)),
          instant_mbps: Number(instantMbps.toFixed(2)),
          avg_mbps: Number((isWarmup ? instantMbps : avg).toFixed(2)),
          bytes: totalBytes,
          is_warmup: isWarmup,
        };
        samples.push(sample);
        emitProgress('upload', ulStartPct + Math.min(1, elapsed / totalPhaseSecs) * ulSpanPct, instantMbps, sample);
        if (elapsed >= totalPhaseSecs) break;
      }

      // Snapshot before aborting upload workers
      const finalElapsed = Math.max(0.05, (performance.now() - phaseStart) / 1000);
      const mSecs = finalElapsed - warmupAnchorSec;
      const mBytes = Math.max(0, totalBytes - warmupAnchorBytes);
      uploadAvgMbps =
        mSecs >= 0.1 && mBytes > 0
          ? (mBytes * 8) / (mSecs * 1_000_000)
          : (totalBytes * 8) / (finalElapsed * 1_000_000);
      uploadPeakMbps = Math.max(peak, uploadAvgMbps);
      bytesUploaded = totalBytes;

      phaseAbort.abort();
      signal.removeEventListener('abort', onRootAbort);
      await Promise.allSettled(workers);

      if (signal.aborted) {
        emitProgress('cancelled', 0, 0, null, '测速已停止');
        return null;
      }
      if (bytesUploaded === 0 && lastErr) {
        throw lastErr;
      }
    }

    const totalDurationSecs = Math.max(0.1, (performance.now() - testStartMs) / 1000);
    const result = {
      id: taskId,
      created_at: new Date().toISOString(),
      node: activeNode,
      mode,
      download_avg_mbps: Number(downloadAvgMbps.toFixed(2)),
      download_peak_mbps: Number(downloadPeakMbps.toFixed(2)),
      upload_avg_mbps: Number(uploadAvgMbps.toFixed(2)),
      upload_peak_mbps: Number(uploadPeakMbps.toFixed(2)),
      latency,
      duration_secs: Number(totalDurationSecs.toFixed(2)),
      bytes_downloaded: bytesDownloaded,
      bytes_uploaded: bytesUploaded,
      total_bytes: bytesDownloaded + bytesUploaded,
      samples,
      executor_label: 'Browser Direct (Extension) → Official Node',
      status: 'completed',
    };

    onEvent({ type: 'speed_test_completed', payload: result });
    return result;
  } finally {
    if (sessionKey) {
      await closeDirectSession(activeNode, sessionKey, fetchFn);
    }
  }
}
