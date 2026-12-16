// SpeedDeck Direct-Connect Bridge Content Script
// Activates ONLY on pages declaring <meta name="speeddeck-app" content="1">.

(function initSpeedDeckBridge() {
  const EXT_VERSION = '1.0.1';
  let activated = false;
  let port = null;

  function isSpeedDeckPage() {
    return Boolean(document.querySelector('meta[name="speeddeck-app"][content="1"]'));
  }

  function ensurePort() {
    if (port) return port;
    port = chrome.runtime.connect({ name: 'speeddeck-bridge' });
    port.onMessage.addListener((msg) => {
      window.postMessage({ source: 'speeddeck-ext', ...msg }, '*');
    });
    port.onDisconnect.addListener(() => {
      port = null;
    });
    return port;
  }

  function activate() {
    if (activated) return;
    if (!isSpeedDeckPage()) return;
    activated = true;

    document.documentElement.dataset.speeddeckExt = EXT_VERSION;
    window.postMessage({ source: 'speeddeck-ext', type: 'ready', version: EXT_VERSION }, '*');

    window.addEventListener('message', (ev) => {
      if (ev.source !== window) return;
      const data = ev.data;
      if (!data || data.source !== 'speeddeck-page') return;

      if (data.type === 'hello') {
        document.documentElement.dataset.speeddeckExt = EXT_VERSION;
        window.postMessage({ source: 'speeddeck-ext', type: 'ready', version: EXT_VERSION }, '*');
        return;
      }

      if (data.type === 'rpc') {
        try {
          const p = ensurePort();
          p.postMessage({
            reqId: data.reqId,
            action: data.action,
            payload: data.payload || {},
          });
        } catch (err) {
          window.postMessage(
            {
              source: 'speeddeck-ext',
              type: 'rpc_response',
              reqId: data.reqId,
              ok: false,
              error: err instanceof Error ? err.message : '插件通信通道中断，请刷新页面重试',
            },
            '*'
          );
        }
      }
    });
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', activate, { once: true });
  } else {
    activate();
  }
})();
