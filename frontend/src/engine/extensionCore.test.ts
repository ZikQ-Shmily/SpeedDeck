// @ts-nocheck
import { describe, expect, it } from 'vitest';
import { computeSessionToken, md5Hex } from '../../../extension/md5.js';
import {
  computeLatencyStats,
  isAllowedPublicIp,
  normalizeIsp,
  normalizeProvince,
  rankAutoCandidates,
  SlidingWindowRate,
} from '../../../extension/core.js';

describe('SpeedDeck Direct Extension Core', () => {
  it('computes exact RFC 1321 MD5 and protocol session token', () => {
    expect(md5Hex('')).toBe('d41d8cd98f00b204e9800998ecf8427e');
    expect(md5Hex('abc')).toBe('900150983cd24fb0d6963f7d28e17f72');
    expect(computeSessionToken('TS0123456789ABCDEF', 1797356000, 200)).toBe(
      'ad9dd9d759f9a2252b4ec78581cdb259'
    );
  });

  it('enforces strict public-IP SSRF protection', () => {
    for (const bad of [
      '127.0.0.1',
      '10.0.0.1',
      '172.16.5.1',
      '192.168.1.10',
      '169.254.10.20',
      '100.64.1.1',
      '0.0.0.0',
      '224.0.0.1',
      '::1',
      'fe80::1',
    ]) {
      expect(isAllowedPublicIp(bad)).toBe(false);
    }
    expect(isAllowedPublicIp('112.90.72.190')).toBe(true);
    expect(isAllowedPublicIp('183.235.59.38')).toBe(true);
  });

  it('normalizes Chinese/English provinces and CN ISP names including CHINA169/CNC', () => {
    expect(normalizeProvince('广东省')).toBe('广东');
    expect(normalizeProvince('Guangdong')).toBe('广东');
    expect(normalizeProvince('北京市')).toBe('北京');
    expect(normalizeIsp('CNC Group CHINA169 Guangdong Province Network')).toBe('联通');
    expect(normalizeIsp('China Telecom CHINANET')).toBe('电信');
    expect(normalizeIsp('China Mobile CMNET')).toBe('移动');
    expect(normalizeIsp('CERNET')).toBe('教育网');
  });

  it('ranks same-city/same-ISP :65499 candidates first with cross-province fallback', () => {
    const mockNodes = [
      { id: '1', ip: '1.1.1.1', port: 9443, name: '深圳联通2', province: '广东', city: '深圳', isp: '联通' },
      { id: '2', ip: '1.1.1.2', port: 65499, name: '深圳联通', province: '广东', city: '深圳', isp: '联通' },
      { id: '3', ip: '1.1.1.3', port: 65499, name: '广州联通', province: '广东', city: '广州', isp: '联通' },
      { id: '4', ip: '1.1.1.4', port: 65499, name: '上海联通', province: '上海', city: '上海', isp: '联通' },
      { id: '5', ip: '1.1.1.5', port: 65499, name: '北京电信', province: '北京', city: '北京', isp: '电信' },
    ];
    const ranked = rankAutoCandidates(
      mockNodes,
      { province: '广东省', city: '深圳市', isp: 'CNC Group CHINA169' },
      5
    );
    expect(ranked[0].name).toBe('深圳联通');
    expect(ranked[1].name).toBe('深圳联通2');
    expect(ranked[2].name).toBe('广州联通');
    expect(ranked[3].name).toBe('上海联通');
  });

  it('computes accurate 1s sliding window throughput and latency stats', () => {
    const win = new SlidingWindowRate(1.0);
    for (let i = 0; i <= 12; i++) {
      const t = i * 0.25;
      win.record(t, Math.round(t * 12_500_000)); // 100 Mbps
    }
    expect(win.currentMbps()).toBeCloseTo(100, 1);

    const lat = computeLatencyStats([20, 24, 22, 26], 5, 1);
    expect(lat.avg_ms).toBe(23);
    expect(lat.jitter_ms).toBe(3.33);
    expect(lat.tcp_fail_rate_pct).toBe(20);
    expect(lat.icmp_loss_pct).toBeNull();
    expect(lat.probe_method).toBe('http_rtt');
  });
});
