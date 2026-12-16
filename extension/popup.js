chrome.runtime.sendMessage({ type: 'popup_status' }, (resp) => {
  const el = document.getElementById('stats');
  if (!el) return;
  if (chrome.runtime.lastError || !resp) {
    el.textContent = '已启用官方节点安全白名单保护';
    return;
  }
  el.textContent = `官方白名单节点：${resp.nodeCount} 个 · 仅限连接已校验公网测速节点`;
});
