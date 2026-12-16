import { describe, expect, it } from 'vitest';
import type { BatchNodeResult, NodeItem } from '../api/types';
import {
  convertFromMbps,
  formatBytes,
  formatSpeedWithUnit,
  sortNodesByLatency,
} from './format';

describe('Speed unit formatting', () => {
  it('converts Mbps accurately to Gbps, MB/s, and GB/s', () => {
    expect(convertFromMbps(1000, 'mbps')).toBe(1000);
    expect(convertFromMbps(1000, 'gbps')).toBe(1);
    expect(convertFromMbps(800, 'mbps_bytes')).toBe(100);
    expect(convertFromMbps(8000, 'gbps_bytes')).toBe(1);
    expect(formatSpeedWithUnit(500, 'mbps')).toBe('500.0 Mbps');
    expect(formatSpeedWithUnit(400, 'mbps_bytes')).toBe('50.00 MB/s');
  });

  it('formats byte counts clearly', () => {
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(1024)).toBe('1.0 KB');
    expect(formatBytes(1048576)).toBe('1.00 MB');
  });
});

describe('Batch latency sorting (untested/timeout pinned last)', () => {
  it('pins untested, timeout, failed, and cancelled nodes at the end for both asc and desc', () => {
    const nodes: NodeItem[] = Array.from({ length: 600 }, (_, i) => ({
      id: `sd_${i}`,
      ip: `1.2.${Math.floor(i / 250)}.${(i % 250) + 1}`,
      port: 65499,
      name: `节点_${String(i).padStart(3, '0')}`,
      province: '广东',
      city: '广州',
      isp: '联通',
    }));

    const results: Record<string, BatchNodeResult> = {
      sd_0: { node_id: 'sd_0', status: 'timeout', latency_ms: null, error: '超时' },
      sd_1: { node_id: 'sd_1', status: 'ok', latency_ms: 45.2, error: null },
      sd_2: { node_id: 'sd_2', status: 'failed', latency_ms: null, error: '拒绝' },
      sd_350: { node_id: 'sd_350', status: 'ok', latency_ms: 12.8, error: null },
      sd_599: { node_id: 'sd_599', status: 'ok', latency_ms: 88.5, error: null },
    };

    const asc = sortNodesByLatency(nodes, results, 'asc');
    expect(asc).toHaveLength(600);
    expect(asc[0].id).toBe('sd_350');
    expect(asc[1].id).toBe('sd_1');
    expect(asc[2].id).toBe('sd_599');
    // Index 3..599 must all be non-ok / untested
    expect(results[asc[3].id]?.status).not.toBe('ok');

    const desc = sortNodesByLatency(nodes, results, 'desc');
    expect(desc).toHaveLength(600);
    expect(desc[0].id).toBe('sd_599');
    expect(desc[1].id).toBe('sd_1');
    expect(desc[2].id).toBe('sd_350');
    expect(results[desc[3].id]?.status).not.toBe('ok');
  });
});
