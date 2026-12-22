# SpeedDeck Privacy Policy / 隐私政策

**Last Updated / 最后更新日期：** 2026-12-22  
**Live URL / 在线地址：** https://speeddeck.chaji.de/privacy.html

## 简体中文

SpeedDeck（测速台）及其浏览器扩展（**SpeedDeck 测速台 · 浏览器直连插件**）是开源、无广告的网络测速工具。我们严格遵循最小权限与本地优先原则，**不收集、不存储、不出售、不向任何第三方共享您的个人身份信息**。

- **无账号、无统计埋点**：不要求注册登录，无广告 SDK 或行为追踪脚本。
- **测速历史仅保存在本地**：桌面端与 CLI 保存在本地 SQLite，网页版保存在本地 `localStorage`，不会上报到任何开发者服务器；导出结果默认隐藏用户敏感 IP。
- **无远程代码执行**：扩展的全部代码均完整打包在扩展包内，远程仅获取只读 JSON 节点清单。
- **临时归属地与运营商识别**：仅在用户触发“自动优选节点”时于内存中查询公开 IP 归属接口（`myip.ipip.net`、`cip.cc`、`ip-api.com`、`ipwho.is`），用于匹配最近同运营商测速节点，不持久化、不回传开发者服务器。
- **严格节点白名单与 SSRF 防护**：测速与批量延迟检测仅允许连接官方公网节点清单中已校验的地址，自动拦截内网、回环及链路本地地址。
- **权限范围最小化**：内容脚本仅在 `https://speeddeck.chaji.de/*`（及本地开发地址 `localhost` / `127.0.0.1`）运行；`declarativeNetRequestWithHostAccess` 规则仅作用于 `http://*/speed/` 测速协议请求。

---

## English

SpeedDeck and its Chrome extension (**SpeedDeck Direct**) are open-source, ad-free network speed test tools built with local-first and least-privilege principles. **We do not collect, store, sell, or share any personally identifiable information (PII).**

- **Zero Tracking or Accounts**: No sign-in, no analytics, no telemetry, and no advertising SDKs.
- **Local-Only Data**: Speed test history, favorites, and settings remain strictly on the user's device (`localStorage` on Web, local SQLite on Desktop/CLI). Exported cards, CSV, and JSON omit sensitive IP information by default.
- **No Remote Code**: All extension JavaScript is bundled in the signed extension package; only read-only JSON node catalog data is fetched remotely.
- **Transient IP/ISP Lookup**: Only when automatic node selection is invoked does the extension query public IP geolocation services (`myip.ipip.net`, `cip.cc`, `ip-api.com`, `ipwho.is`) in memory to select the closest matching ISP speed test server. No IP address is logged or transmitted to any developer server.
- **Strict Public Node Allowlist**: All speed tests connect directly from the user's browser to verified public servers in the official node catalog, blocking private/RFC1918/loopback/link-local addresses.
- **Minimal Scoped Permissions**: Content scripts run only on `https://speeddeck.chaji.de/*` (plus `localhost` / `127.0.0.1`), and `declarativeNetRequestWithHostAccess` modifies headers strictly on `http://*/speed/` speed test protocol requests.

## Contact / 联系方式

Source code & issues: https://github.com/ZikQ-Shmily/SpeedDeck
