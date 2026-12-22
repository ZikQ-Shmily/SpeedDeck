// @ts-nocheck
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { reactive } from 'vue';
import { computeSessionToken, md5Hex } from '../../../extension/md5.js';
import {
  computeLatencyStats,
  isAllowedPublicIp,
  normalizeIsp,
  normalizeProvince,
  parseMyIpIpipNet,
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
    expect(
      normalizeIsp('No.31,Jin-rong Street CHINANET jiangsu province network chinatelecom.cn', 4134)
    ).toBe('电信');
    expect(normalizeIsp('No.31,Jin-rong Street', 4134)).toBe('电信');
    expect(normalizeIsp('Unknown', 4837)).toBe('联通');
    expect(normalizeIsp('Unknown', 9808)).toBe('移动');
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

  it('parses domestic myip.ipip.net responses accurately', () => {
    const g1 = parseMyIpIpipNet('当前 IP：120.87.34.8  来自于：中国 广东 韶关  联通');
    expect(g1).toMatchObject({
      ip: '120.87.34.8',
      province: '广东',
      city: '韶关',
      isp: '联通',
      source: 'myip.ipip.net',
    });

    const g2 = parseMyIpIpipNet('当前 IP：1.2.3.4  来自于：中国 上海  电信');
    expect(g2).toMatchObject({
      province: '上海',
      city: '上海',
      isp: '电信',
    });
  });

  it('strips Vue reactive Proxy wrappers so structuredClone/postMessage never fails', () => {
    const proxyPayload = reactive({
      candidates: [{ id: 'sd_1', ip: '112.90.72.190', port: 65499, name: '深圳联通' }],
      config: { download_threads: 8, upload_threads: 4 },
    });
    expect(() => structuredClone(proxyPayload)).toThrow();
    const plain = JSON.parse(JSON.stringify(proxyPayload));
    expect(() => structuredClone(plain)).not.toThrow();
    expect(plain.candidates[0].name).toBe('深圳联通');
  });

  it('keeps Chrome Web Store manifest & DNR rules strictly scoped', () => {
    const manifest = JSON.parse(
      readFileSync(resolve(process.cwd(), '../extension/manifest.json'), 'utf8')
    );
    const rules = JSON.parse(
      readFileSync(resolve(process.cwd(), '../extension/rules.json'), 'utf8')
    );
    expect(manifest.manifest_version).toBe(3);
    expect(manifest.short_name.length).toBeLessThanOrEqual(12);
    expect(manifest.permissions).toEqual(['declarativeNetRequestWithHostAccess']);
    expect(manifest.content_scripts[0].matches).not.toContain('<all_urls>');
    expect(manifest.content_scripts[0].matches).toContain('https://speeddeck.chaji.de/*');
    expect(rules[0].condition.urlFilter).toBe('|http://*/speed/');
  });
});
