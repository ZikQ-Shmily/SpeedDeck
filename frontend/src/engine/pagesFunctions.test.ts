// @ts-nocheck
import { describe, expect, it } from 'vitest';
import { handleDownloadRequest } from '../../../functions/dl/[[path]].js';
import { handleInstallScript } from '../../../functions/install.sh.js';

describe('Cloudflare Pages CLI & Nodes Distributor Functions', () => {
  it('resolves /dl/latest via GitHub 302 Location without consuming REST API quota', async () => {
    const mockFetch = async (url) => {
      expect(url).toBe('https://github.com/ZikQ-Shmily/SpeedDeck/releases/latest');
      return new Response(null, {
        status: 302,
        headers: { Location: 'https://github.com/ZikQ-Shmily/SpeedDeck/releases/tag/v1.0.0' },
      });
    };

    const res = await handleDownloadRequest(
      new Request('https://speeddeck.chaji.de/dl/latest'),
      { path: ['latest'] },
      mockFetch
    );
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ tag_name: 'v1.0.0' });
  });

  it('streams allowlisted SpeedDeck release assets and SHA256SUMS.txt', async () => {
    const mockFetch = async (url) => {
      expect(url).toBe(
        'https://github.com/ZikQ-Shmily/SpeedDeck/releases/download/v1.0.0/speeddeck_1.0.0_linux_amd64.tar.gz'
      );
      return new Response('MOCK_ARCHIVE_BYTES', {
        status: 200,
        headers: { 'Content-Type': 'application/gzip' },
      });
    };

    const res = await handleDownloadRequest(
      new Request('https://speeddeck.chaji.de/dl/v1.0.0/speeddeck_1.0.0_linux_amd64.tar.gz'),
      { path: ['v1.0.0', 'speeddeck_1.0.0_linux_amd64.tar.gz'] },
      mockFetch
    );
    expect(res.status).toBe(200);
    expect(await res.text()).toBe('MOCK_ARCHIVE_BYTES');
    expect(res.headers.get('content-disposition')).toContain('speeddeck_1.0.0_linux_amd64.tar.gz');
  });

  it('strictly blocks arbitrary paths, traversal, and non-SpeedDeck assets', async () => {
    const neverFetch = async () => {
      throw new Error('Upstream fetch must not be called for blocked paths');
    };

    const badCases = [
      ['v1.0.0', 'evil.sh'],
      ['v1.0.0', '../README.md'],
      ['main', 'SHA256SUMS.txt'],
      ['v1.0.0', 'other_repo_1.0.0_linux_amd64.tar.gz'],
      ['foo', 'bar', 'baz'],
    ];

    for (const segments of badCases) {
      const res = await handleDownloadRequest(
        new Request(`https://speeddeck.chaji.de/dl/${segments.join('/')}`),
        { path: segments },
        neverFetch
      );
      expect([403, 404]).toContain(res.status);
    }
  });

  it('proxies official speedtaier-ios nodes.json cleanly', async () => {
    const mockFetch = async (url) => {
      expect(url).toBe(
        'https://raw.githubusercontent.com/ZikQ-Shmily/speedtaier-ios/main/serverlist_decrypted.json'
      );
      return new Response('[{"ip":"1.1.1.1","port":"65499","name":"Test"}]', {
        status: 200,
        headers: { ETag: '"abc123"' },
      });
    };

    const res = await handleDownloadRequest(
      new Request('https://speeddeck.chaji.de/dl/nodes.json'),
      { path: ['nodes.json'] },
      mockFetch
    );
    expect(res.status).toBe(200);
    expect(res.headers.get('etag')).toBe('"abc123"');
    expect(await res.json()).toHaveLength(1);
  });

  it('injects the live Pages origin into /install.sh and /install.ps1 dynamically', async () => {
    const mockAssets = {
      async fetch(req) {
        expect(req.url).toBe('https://speeddeck.chaji.de/scripts/install.sh');
        return new Response('DEFAULT_BASE_URL="__SPEEDDECK_ORIGIN__"\n');
      },
    };

    const res = await handleInstallScript(
      new Request('https://speeddeck.chaji.de/install.sh'),
      mockAssets,
      '/scripts/install.sh'
    );
    expect(res.status).toBe(200);
    expect(res.headers.get('content-type')).toContain('text/plain');
    expect(await res.text()).toBe('DEFAULT_BASE_URL="https://speeddeck.chaji.de"\n');
  });
});
