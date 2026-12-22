# SpeedDeck 浏览器直连插件 · Chrome Web Store 上架指南

本指南包含将 **SpeedDeck 测速台 · 浏览器直连插件** 提交至 [Chrome Web Store Developer Dashboard](https://chrome.google.com/webstore/devconsole/) 所需的全部文件清单与可直接复制粘贴的审核表单文案。

> **为什么上传 `.zip` 而不是 `.crx`？**  
> Chrome Web Store 仅接受 `.zip` 格式（且 `manifest.json` 必须直接位于压缩包根目录）。审核通过后，Google 官方服务器会自动签名并编译为官方 `.crx` 分发给所有 Chrome 用户，用户点击「添加至 Chrome」即可安装并自动更新，无需保留本地源文件。

---

## 一、本地已就绪的上传文件（全部位于 `dist/chrome-web-store/`）

| 文件名 | 用途 | 规格校验 |
|---|---|---|
| `speeddeck-chrome-webstore.zip` | 扩展程序包（Program Package） | Manifest V3、`manifest.json` 在根目录、权限已最小化 |
| `store-icon-128x128.png` | 商店图标（Store Icon） | 128×128 RGBA PNG（96×96 居中 + 16px 透明留白） |
| `screenshot-1-speedtest-dark-1280x800.png` | 商店截图 1（深色测速主页） | 1280×800 24-bit 无透明通道 PNG |
| `screenshot-2-nodes-1280x800.png` | 商店截图 2（测速节点管理） | 1280×800 24-bit 无透明通道 PNG |
| `screenshot-3-speedtest-light-1280x800.png` | 商店截图 3（浅色测速主页） | 1280×800 24-bit 无透明通道 PNG |
| `promo-small-440x280.png` | 小型宣传图（Small Promo Tile） | 440×280 24-bit 无透明通道 PNG |
| `promo-marquee-1400x560.png` | 大型宣传图（Marquee，可选） | 1400×560 24-bit 无透明通道 PNG |

如需重新生成扩展上传包，可执行：

```bash
python3 scripts/pack_extension.py
```

---

## 二、后台逐步填写文案（直接复制粘贴）

打开开发者后台：https://chrome.google.com/webstore/devconsole/ → 点击 **「Add new item（新增项）」** → 上传 `speeddeck-chrome-webstore.zip`。

### 1. Store Listing（商品详情）

- **Primary Language（主要语言）**：`Chinese (Simplified)`（简体中文）
- **Category（类别）**：`Tools`（工具）
- **Official URL / Homepage**：`https://speeddeck.chaji.de`
- **Support URL**：`https://github.com/ZikQ-Shmily/SpeedDeck/issues`
- **Description（详细说明，直接复制）**：

```text
SpeedDeck（测速台）浏览器直连插件是开源网络测速工具 SpeedDeck 网页版（https://speeddeck.chaji.de）的官方配套扩展。

【核心特性】
• 浏览器直连测速，零服务器流量：所有延迟探测、下载测速与上传测速均直接由当前浏览器连接官方公网测速节点完成，不经过任何中转服务器，真实反映本机宽带速度。
• 智能地区与运营商优选：自动识别当前网络的地区与运营商，并发探测候选节点延迟，一键匹配延迟最低、同运营商的测速节点。
• 全量节点管理与批量测延迟：支持按省份、城市、运营商筛选节点，收藏常用节点，并发批量探测节点延迟并按延迟排序。
• 精准双向测速与结果导出：提供实时速率仪表盘、滑动窗口速度曲线、最小/平均/最大延迟与抖动统计，并支持导出测速结果图片、CSV 与 JSON。
• 开源、轻量、零追踪：基于 MIT 协议完全开源，无广告、无账号注册、无统计埋点，测速记录仅保存在本地浏览器，并内置严格的官方公网节点白名单与 SSRF 防护。

---

SpeedDeck Direct is the official companion extension for the open-source SpeedDeck web speed test (https://speeddeck.chaji.de).

Key Features:
• Direct Browser-to-Node Testing (Zero Relay Server): All latency, download, and upload tests run directly from your browser to verified public speed test servers.
• Smart Region & ISP Auto-Selection: Automatically detects your network region/ISP in memory and selects the lowest-latency matching node.
• Concurrent Batch Latency Testing: Filter nodes by province, city, or ISP and probe latency concurrently with real-time progress.
• Privacy-First & Open Source (MIT): Zero ads, zero tracking, local-only history, and strict public-IP allowlist protection.

Source Code: https://github.com/ZikQ-Shmily/SpeedDeck
```

- **Graphic Assets（视觉素材）**：
  - Store icon：`store-icon-128x128.png`
  - Screenshots：上传 3 张 `screenshot-*-1280x800.png`
  - Small promo tile：`promo-small-440x280.png`
  - Marquee promo tile（可选）：`promo-marquee-1400x560.png`

---

### 2. Privacy Practices（隐私权规范 — 关键审核项）

- **Single Purpose Description（单一用途说明，建议填英文便于谷歌审核员快速通过）**：

```text
Connects the SpeedDeck web interface (https://speeddeck.chaji.de) directly from the user's browser to verified public network speed test servers so users can measure download throughput, upload throughput, latency, and jitter without relaying speed test traffic through any intermediary server.
```

- **Permission Justifications（逐项权限理由）**：
  - **`declarativeNetRequestWithHostAccess` justification**：

```text
Used strictly with a single static modifyHeaders rule scoped to "|http://*/speed/" (excluding localhost and 127.0.0.1) to normalize HTTP request headers (setting Accept, Connection, and User-Agent and removing Origin, Referer, and Accept-Encoding) required by the public speed test server protocol. It never modifies or inspects HTTPS traffic or normal user browsing.
```

  - **Host permissions justification**：

```text
The official public speed test catalog contains hundreds of public IPv4 speed test endpoints on dynamic ports updated every 6 hours, so "http://*/*" is necessary to perform direct browser-to-node speed and latency tests. Inside background.js and core.js, every requested target is strictly validated against the official catalog allowlist and an SSRF filter that blocks private, RFC1918, loopback, and link-local IP addresses. The explicit HTTPS host permissions are used solely to fetch the read-only JSON node catalog (speeddeck.chaji.de and raw.githubusercontent.com/ZikQ-Shmily/speedtaier-ios) and to perform transient in-memory region/ISP detection (myip.ipip.net, cip.cc, ipwho.is) when the user runs automatic node selection.
```

- **Are you using remote code?（是否使用远程代码？）**：
  - 选择 **`No, I am not using remote code`**（全部 JS 代码均打包在扩展内，仅远程获取纯 JSON 节点列表数据）。
- **Data Usage（数据使用披露）**：
  - 用户数据收集项：**全部不勾选**（本扩展不向任何开发者服务器收集、存储或上传用户个人数据；测速历史仅存于用户本地浏览器，IP 归属查询仅在内存中临时用于匹配同运营商节点）。
  - 勾选底部的 **3 条合规认证**（不向第三方出售数据、不用于核心功能以外的用途、不用于信用或借贷评估）。
- **Privacy Policy URL（隐私政策网址）**：

```text
https://speeddeck.chaji.de/privacy.html
```

---

### 3. Distribution & Review Notes（分发与审核说明）

- **Visibility**：`Public`（公开）
- **Distribution**：`All regions`（所有地区）
- **Test Instructions（审核测试说明，可填在审核备注栏）**：

```text
1. Click the SpeedDeck extension icon in the Chrome toolbar and click "打开 SpeedDeck 测速台 →" (or open https://speeddeck.chaji.de directly).
2. Confirm the bottom-left status indicator displays "直连已就绪 v1.0.2".
3. Click "开始测速" (Start Speed Test) to measure latency, download, and upload directly from the browser, or switch to the "测速节点" (Nodes) tab to filter and batch-probe official public nodes.
4. Full MIT-licensed source code is publicly auditable at https://github.com/ZikQ-Shmily/SpeedDeck.
```

---

## 三、审核通过后的联动收尾

审核通过并获得谷歌应用商店链接（形如 `https://chromewebstore.google.com/detail/speeddeck/...`）后，发给维护者即可把网页版「下载插件」按钮升级为 **一键跳转谷歌应用商店安装**，并可按需接入 Chrome Web Store Publish API 实现后续 GitHub Release 自动同步上架。
