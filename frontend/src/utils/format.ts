import type { BatchNodeResult, LatencySortOrder, NodeItem, SpeedUnit } from '../api/types';

export const SPEED_UNITS: { value: SpeedUnit; label: string }[] = [
  { value: 'mbps', label: 'Mbps' },
  { value: 'gbps', label: 'Gbps' },
  { value: 'mbps_bytes', label: 'MB/s' },
  { value: 'gbps_bytes', label: 'GB/s' },
];

export function unitLabel(unit: SpeedUnit): string {
  switch (unit) {
    case 'mbps':
      return 'Mbps';
    case 'gbps':
      return 'Gbps';
    case 'mbps_bytes':
      return 'MB/s';
    case 'gbps_bytes':
      return 'GB/s';
  }
}

export function convertFromMbps(mbps: number, unit: SpeedUnit): number {
  switch (unit) {
    case 'mbps':
      return mbps;
    case 'gbps':
      return mbps / 1000;
    case 'mbps_bytes':
      return mbps / 8;
    case 'gbps_bytes':
      return mbps / 8000;
  }
}

export function formatSpeedValue(mbps: number, unit: SpeedUnit): string {
  const v = convertFromMbps(mbps, unit);
  switch (unit) {
    case 'mbps':
      return v >= 100 ? v.toFixed(1) : v.toFixed(2);
    case 'gbps':
      return v.toFixed(3);
    case 'mbps_bytes':
      return v >= 100 ? v.toFixed(1) : v.toFixed(2);
    case 'gbps_bytes':
      return v.toFixed(4);
  }
}

export function formatSpeedWithUnit(mbps: number, unit: SpeedUnit): string {
  return `${formatSpeedValue(mbps, unit)} ${unitLabel(unit)}`;
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const kb = 1024;
  const mb = kb * 1024;
  const gb = mb * 1024;
  if (bytes >= gb) return `${(bytes / gb).toFixed(2)} GB`;
  if (bytes >= mb) return `${(bytes / mb).toFixed(2)} MB`;
  if (bytes >= kb) return `${(bytes / kb).toFixed(1)} KB`;
  return `${Math.round(bytes)} B`;
}

export function formatDateTime(iso: string | null | undefined): string {
  if (!iso) return '未知';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

/**
 * Pure helper: sort nodes by latency while ALWAYS pinning untested, timeout, failed,
 * and cancelled nodes at the end regardless of ascending/descending direction.
 */
export function sortNodesByLatency(
  nodes: NodeItem[],
  results: Record<string, BatchNodeResult>,
  order: LatencySortOrder
): NodeItem[] {
  if (order === 'none') return nodes;
  const copy = [...nodes];
  const getValidMs = (id: string): number | null => {
    const r = results[id];
    if (r && r.status === 'ok' && typeof r.latency_ms === 'number') {
      return r.latency_ms;
    }
    return null;
  };
  copy.sort((a, b) => {
    const la = getValidMs(a.id);
    const lb = getValidMs(b.id);
    if (la !== null && lb !== null) {
      return order === 'asc' ? la - lb : lb - la;
    }
    if (la !== null) return -1;
    if (lb !== null) return 1;
    return a.name.localeCompare(b.name, 'zh-CN');
  });
  return copy;
}
