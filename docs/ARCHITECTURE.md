# SpeedDeck 架构说明

## 1. 三形态统一架构（桌面客户端 · CLI · Cloudflare Pages 纯静态网页）

SpeedDeck 采用零服务器负担的轻量架构，由 Rust 原生核心、共用 Vue 3 前端与浏览器直连扩展组成：

- `crates/core` (`speeddeck-core`)：
  - **节点管理与安全校验 (`nodes.rs`)**：拉取 `ZikQ-Shmily/speedtaier-ios` 节点库，内置编译期快照，支持 ETag / Last-Modified 条件请求、原子落盘与历史快照回滚；严格拦截内网、回环、链路本地、CGNAT 及畸形地址；自动检测节点数量骤变与大规模地址变动异常。
  - **自动优选节点 (`auto_select.rs`)**：自动识别当前网络省份/城市/运营商（完整识别电信/联通 CHINA169/移动 CMNET/广电/教育网），按同城同运营商 → 同省同运营商 → 同省 → 跨省同运营商容灾分层排序并并发测延迟，选出最优节点。
  - **TCP 延迟与抖动测量 (`latency.rs`)**：基于 Tokio 异步握手 RTT 精确测量平均/最小/最大延迟与抖动，明确区分 TCP 失败率与 ICMP 丢包率。
  - **并发批量延迟队列 (`batch.rs`)**：使用 `tokio::sync::Semaphore` 将并发度与节点总数解耦，按需动态处理全量或筛选后的节点队列，支持实时进度更新与取消。
  - **高精度测速引擎 (`engine.rs`)**：多线程异步下载/上传、真实单调时钟 `1s` 滑动窗口 (`SlidingWindowRate`)、独立预热期剔除与稳态结束采样。
  - **任务协调器 (`tasks.rs`)**：统一管理测速与批量延迟生命周期、单任务互斥与状态快照。
- `crates/storage` (`speeddeck-storage`)：
  - 内置 `rusqlite (bundled)`（零系统依赖），管理桌面端与 CLI 的本地测速历史、收藏与应用设置。
- `crates/cli` (`speeddeck`)：
  - 单文件原生二进制，支持自动优选节点测速、交互式菜单、完整命令行参数、`--json` 纯净输出与 `Ctrl+C` 优雅退出。
- `desktop/src-tauri` (`speeddeck-desktop`)：
  - Tauri 2 桌面客户端，通过 IPC 复用 `speeddeck-core` / `speeddeck-storage` 并与网页版共享同一套 Vue 3 UI。
- `frontend/`（Cloudflare Pages 纯静态构建产物 `frontend/dist/`）：
  - Vue 3 + TypeScript + Vite 单页应用，内置双模式适配器（Tauri IPC / Cloudflare Pages 静态网页 + `localStorage`），内嵌 `/nodes.json` 静态快照与 `/extension/speeddeck-extension.zip`。
- `extension/`（Chrome / Edge MV3 浏览器直连插件，40 KB）：
  - 通过 `host_permissions` 与 `declarativeNetRequest`（移除 `Origin`/`Referer`/`Accept-Encoding` 并设置兼容 `User-Agent`）由用户浏览器直连官方测速节点，测速流量 0 经过任何服务器；内置官方公网节点白名单防 SSRF，支持用户侧归属地自动优选节点与全量直连批量延迟探测。
