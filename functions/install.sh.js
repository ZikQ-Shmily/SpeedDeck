// Cloudflare Pages Function: serves /install.sh dynamically bound to this site's origin
// so domestic users can run `bash <(curl -fsSL https://<your-domain>/install.sh)` without hitting GitHub directly.

export async function handleInstallScript(request, assets, scriptAssetPath) {
  if (request.method !== 'GET' && request.method !== 'HEAD') {
    return new Response('Method Not Allowed', { status: 405 });
  }

  const reqUrl = new URL(request.url);
  const templateUrl = new URL(scriptAssetPath, reqUrl.origin);
  const assetResp = await assets.fetch(new Request(templateUrl.toString(), { method: 'GET' }));
  if (!assetResp.ok) {
    return new Response('Installer template not found', { status: 500 });
  }

  const rawText = await assetResp.text();
  const body = rawText.replaceAll('__SPEEDDECK_ORIGIN__', reqUrl.origin);

  return new Response(request.method === 'HEAD' ? null : body, {
    status: 200,
    headers: {
      'Content-Type': 'text/plain; charset=utf-8',
      'Cache-Control': 'public, max-age=300',
      'X-Content-Type-Options': 'nosniff',
    },
  });
}

export async function onRequest(context) {
  return handleInstallScript(context.request, context.env.ASSETS, '/scripts/install.sh');
}
