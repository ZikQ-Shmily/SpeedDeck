// Cloudflare Pages Function: strict allowlist distributor for SpeedDeck official
// GitHub Releases assets and official ZikQ-Shmily/speedtaier-ios node list.
// Never acts as an open proxy — only exact SpeedDeck release filenames and official nodes.json are allowed.

const REPO = 'ZikQ-Shmily/SpeedDeck';
const OFFICIAL_NODES_URL =
  'https://raw.githubusercontent.com/ZikQ-Shmily/speedtaier-ios/main/serverlist_decrypted.json';

const TAG_RE = /^v\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;
const ALLOWED_ASSET_RE =
  /^(?:SHA256SUMS\.txt|speeddeck_\d+\.\d+\.\d+_(?:linux|darwin|windows)_(?:amd64|arm64)\.(?:tar\.gz|zip)|SpeedDeck_\d+\.\d+\.\d+_(?:macos_(?:arm64|x64)\.dmg|windows_x64_(?:setup|portable)\.exe|chrome_edge_extension\.zip))$/;

const USER_AGENT = 'SpeedDeck-Pages-Distributor/1.0';

function jsonResponse(body, status = 200, cacheControl = 'public, max-age=120, s-maxage=300') {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      'Content-Type': 'application/json; charset=utf-8',
      'Cache-Control': cacheControl,
      'Access-Control-Allow-Origin': '*',
      'X-Content-Type-Options': 'nosniff',
    },
  });
}

async function resolveLatestTag(fetchFn = fetch) {
  // Primary: follow-less HEAD/GET on github.com/releases/latest avoids api.github.com 60 req/hr IP quota
  try {
    const resp = await fetchFn(`https://github.com/${REPO}/releases/latest`, {
      method: 'GET',
      redirect: 'manual',
      headers: { 'User-Agent': USER_AGENT },
    });
    const loc = resp.headers.get('location') || '';
    const m = loc.match(/\/releases\/tag\/(v\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)/);
    if (m && TAG_RE.test(m[1])) {
      return m[1];
    }
  } catch {
    // fall through to API fallback
  }

  // Fallback: GitHub REST API
  const apiResp = await fetchFn(`https://api.github.com/repos/${REPO}/releases/latest`, {
    headers: {
      'User-Agent': USER_AGENT,
      Accept: 'application/vnd.github+json',
    },
  });
  if (!apiResp.ok) {
    throw new Error(`Upstream latest release lookup failed (HTTP ${apiResp.status})`);
  }
  const data = await apiResp.json();
  const tag = typeof data?.tag_name === 'string' ? data.tag_name.trim() : '';
  if (!TAG_RE.test(tag)) {
    throw new Error('Invalid release tag returned by upstream');
  }
  return tag;
}

export async function handleDownloadRequest(request, params, fetchFn = fetch) {
  if (request.method !== 'GET' && request.method !== 'HEAD') {
    return jsonResponse({ error: 'Method Not Allowed' }, 405, 'no-store');
  }

  const rawSegments = Array.isArray(params?.path)
    ? params.path
    : typeof params?.path === 'string'
      ? params.path.split('/').filter(Boolean)
      : [];
  let segments;
  try {
    segments = rawSegments.map((s) => decodeURIComponent(String(s)));
  } catch {
    return jsonResponse({ error: 'Bad Request' }, 400, 'no-store');
  }

  // Route 1: GET /dl/latest -> { tag_name: "v1.0.0" }
  if (segments.length === 1 && segments[0] === 'latest') {
    try {
      const tag = await resolveLatestTag(fetchFn);
      return jsonResponse({ tag_name: tag }, 200, 'public, max-age=120, s-maxage=300');
    } catch (err) {
      return jsonResponse(
        { error: err instanceof Error ? err.message : 'Failed to resolve latest release' },
        502,
        'no-store'
      );
    }
  }

  // Route 2: GET /dl/nodes.json -> official ZikQ-Shmily/speedtaier-ios serverlist
  if (segments.length === 1 && segments[0] === 'nodes.json') {
    const reqHeaders = new Headers({ 'User-Agent': USER_AGENT });
    const inm = request.headers.get('if-none-match');
    if (inm) reqHeaders.set('If-None-Match', inm);

    const upstream = await fetchFn(OFFICIAL_NODES_URL, {
      method: request.method,
      headers: reqHeaders,
      cf: { cacheEverything: true, cacheTtl: 1800 },
    });

    if (upstream.status === 304) {
      return new Response(null, {
        status: 304,
        headers: {
          'Access-Control-Allow-Origin': '*',
          'Cache-Control': 'public, max-age=300, s-maxage=1800',
        },
      });
    }
    if (!upstream.ok) {
      return jsonResponse(
        { error: `Failed to fetch official node catalog (HTTP ${upstream.status})` },
        502,
        'no-store'
      );
    }

    const headers = new Headers({
      'Content-Type': 'application/json; charset=utf-8',
      'Cache-Control': 'public, max-age=300, s-maxage=1800',
      'Access-Control-Allow-Origin': '*',
      'X-Content-Type-Options': 'nosniff',
    });
    const etag = upstream.headers.get('etag');
    const lastMod = upstream.headers.get('last-modified');
    if (etag) headers.set('ETag', etag);
    if (lastMod) headers.set('Last-Modified', lastMod);

    return new Response(request.method === 'HEAD' ? null : upstream.body, {
      status: 200,
      headers,
    });
  }

  // Route 3: GET /dl/<tag>/<asset> -> official SpeedDeck GitHub Release binary / checksum
  if (segments.length === 2) {
    const [tag, asset] = segments;
    if (!TAG_RE.test(tag) || !ALLOWED_ASSET_RE.test(asset)) {
      return jsonResponse({ error: 'Forbidden: asset not in SpeedDeck allowlist' }, 403, 'no-store');
    }

    const upstreamUrl = `https://github.com/${REPO}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(asset)}`;
    const upstream = await fetchFn(upstreamUrl, {
      method: request.method,
      redirect: 'follow',
      headers: { 'User-Agent': USER_AGENT },
      cf: { cacheEverything: true, cacheTtl: 86400 },
    });

    if (!upstream.ok) {
      return jsonResponse(
        { error: `Release asset unavailable (HTTP ${upstream.status})` },
        upstream.status === 404 ? 404 : 502,
        'no-store'
      );
    }

    const headers = new Headers({
      'Cache-Control': 'public, max-age=3600, s-maxage=86400',
      'Access-Control-Allow-Origin': '*',
      'X-Content-Type-Options': 'nosniff',
    });
    const ct = upstream.headers.get('content-type');
    const cl = upstream.headers.get('content-length');
    const etag = upstream.headers.get('etag');
    headers.set(
      'Content-Type',
      asset === 'SHA256SUMS.txt' ? 'text/plain; charset=utf-8' : ct || 'application/octet-stream'
    );
    if (cl) headers.set('Content-Length', cl);
    if (etag) headers.set('ETag', etag);
    if (asset !== 'SHA256SUMS.txt') {
      headers.set('Content-Disposition', `attachment; filename="${asset}"`);
    }

    return new Response(request.method === 'HEAD' ? null : upstream.body, {
      status: 200,
      headers,
    });
  }

  return jsonResponse({ error: 'Not Found' }, 404, 'no-store');
}

export async function onRequest(context) {
  return handleDownloadRequest(context.request, context.params);
}
