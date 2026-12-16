// Cloudflare Pages Function: serves /install.ps1 dynamically bound to this site's origin
// so domestic Windows users can run `irm https://<your-domain>/install.ps1 | iex` without hitting GitHub directly.

import { handleInstallScript } from './install.sh.js';

export async function onRequest(context) {
  return handleInstallScript(context.request, context.env.ASSETS, '/scripts/install.ps1');
}
