<p align="center">
  <img src="assets/logo.svg" alt="SpeedDeck Logo" width="440" />
</p>

<p align="center">
  <strong>开源、轻量、无广告、跨平台的网络测速工具（Windows / macOS 桌面客户端 · CLI 命令行 · Cloudflare Pages 网页版）</strong>
</p>

<p align="center">
  <a href="https://github.com/ZikQ-Shmily/SpeedDeck/releases/latest">
    <img src="https://img.shields.io/github/v/release/ZikQ-Shmily/SpeedDeck?style=flat-square&color=0EA5E9" alt="Release" />
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/github/license/ZikQ-Shmily/SpeedDeck?style=flat-square&color=10B981" alt="License" />
  </a>
  <a href="https://github.com/ZikQ-Shmily/SpeedDeck/actions/workflows/ci.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/ZikQ-Shmily/SpeedDeck/ci.yml?branch=main&label=CI&style=flat-square" alt="CI Status" />
  </a>
  <a href="https://github.com/ZikQ-Shmily/SpeedDeck/releases">
    <img src="https://img.shields.io/github/downloads/ZikQ-Shmily/SpeedDeck/total?style=flat-square&color=6366F1" alt="Downloads" />
  </a>
  <img src="https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux%20%7C%20Cloudflare%20Pages-334155?style=flat-square" alt="Supported Platforms" />
</p>

---

## 项目介绍

**SpeedDeck（测速台）** 是一个使用 **Rust + Vue 3 + TypeScript** 从零独立构建的开源跨平台网络测速工具，提供三种零服务器负担的使用形态：

1. **Windows / macOS 桌面客户端**（Tauri 2，提供 Windows 安装版/便携版、macOS Apple Silicon 与 Intel DMG）
2. **跨平台 CLI 命令行**（`speeddeck` 单文件原生二进制，零运行时依赖，支持 Linux / macOS / Windows 一键运行与自动化 JSON 输出）
3. **Cloudflare Pages 纯静态网页版**（零后端静态托管，配合 40 KB Chrome / Edge 浏览器直连插件，**测速流量 100% 由浏览器直连官方节点，0 服务器流量**）

所有形态统一使用同一套官方节点源、自动优选节点策略与高精度测速统计逻辑；桌面客户端与 Cloudflare Pages 网页版共用同一套 Vue 3 界面。

> **独立性说明**：SpeedDeck 为完全独立的开源项目，统一使用原创 SpeedDeck 品牌视觉，不包含中国信通院官方 Logo，不暗示获得任何官方机构授权或背书。

---

## 核心特性

- **自动优选节点**：启动及测速时自动识别当前网络省份、城市与运营商，并发探测同省/同运营商候选官方节点延迟并优选最低延迟节点（支持节点繁忙时自动容灾切换，也可随时手动指定任意节点）。
- **统一 Rust 测速核心**：多线程异步下载/上传、真实单调时钟 `1s` 滑动窗口采样、独立预热期剔除与稳态结束采样，保障高并发下的速率与流量统计准确可靠。
- **严谨的网络指标定义**：明确区分 TCP / HTTP 延迟、抖动与探测失败率，绝不将其冒充 ICMP 丢包率；支持 `Mbps`、`Gbps`、`MB/s`、`GB/s` 四种单位实时切换。
- **全量并发批量延迟探测**：采用有限并发任务队列，自动适配节点库规模动态处理全部或筛选后的节点；支持实时进度、随时真正取消任务、按延迟升/降序排列（未测与超时节点始终置底）与虚拟滚动流畅渲染。
- **唯一指定节点源与多重安全校验**：统一使用 [`ZikQ-Shmily/speedtaier-ios`](https://github.com/ZikQ-Shmily/speedtaier-ios) 节点库，内置编译期快照；支持后台每 6 小时条件更新、严格公网 IP 校验（拦截内网/回环/链路本地/CGNAT）、异常数量/大规模地址变动拦截与历史回滚。
- **零服务器成本 Cloudflare Pages 网页版**：纯静态站点托管 + 40 KB Chrome/Edge 浏览器直连插件，免登录、免密码、0 服务器流量；历史记录、收藏与设置仅保存在用户本机浏览器 `localStorage`（桌面端与 CLI 保存在本地 SQLite），支持 CSV / JSON / 品牌 PNG 结果图隐私导出。

---

## 真实运行效果

### 桌面端 / 网页端共用界面（网络测速）

<p align="center">
  <img src="assets/screenshots/speedtest.png" alt="SpeedDeck 实时网络测速界面" width="900" />
</p>

### 测速节点管理与批量延迟探测

<p align="center">
  <img src="assets/screenshots/nodes.png" alt="SpeedDeck 测速节点管理界面" width="900" />
</p>

### CLI 命令行实测效果

```text
$ speeddeck --province 广东 --city 广州 --isp 联通 --duration 4 --warmup 1 --threads 8
▸ 目标节点: 广州联通 [广东/广州/联通] (218.107.8.18:65499)

  SpeedDeck (测速台) 测速报告
────────────────────────────────────────────────────────────────
  测速节点         广州联通 (广东 / 广州 / 联通)
  节点地址         218.107.8.18:65499
  下载速率         277.09 Mbps   (峰值 349.90 Mbps)
  上传速率         285.63 Mbps   (峰值 319.24 Mbps)
  TCP 延迟         23.10 ms   (最小 8.96 ms / 最大 90.58 ms)
  网络抖动         33.04 ms   |   TCP 连接失败率: 0.0% (0/6)
  测试耗时         10.61 s   |   消耗流量: 347.82 MB (下行 173.51 MB / 上行 174.31 MB)
────────────────────────────────────────────────────────────────
```

---

## 一、桌面客户端下载（v1.0.0）

前往 [GitHub Releases](https://github.com/ZikQ-Shmily/SpeedDeck/releases/tag/v1.0.0) 或直接下载对应平台安装包：

| 平台 | 架构 / 形态 | 下载链接 |
|---|---|---|
| **Windows** | x64 安装版（NSIS） | [SpeedDeck_1.0.0_windows_x64_setup.exe](https://github.com/ZikQ-Shmily/SpeedDeck/releases/download/v1.0.0/SpeedDeck_1.0.0_windows_x64_setup.exe) |
| **Windows** | x64 便携版（免安装） | [SpeedDeck_1.0.0_windows_x64_portable.exe](https://github.com/ZikQ-Shmily/SpeedDeck/releases/download/v1.0.0/SpeedDeck_1.0.0_windows_x64_portable.exe) |
| **macOS** | Apple Silicon（ARM64 DMG） | [SpeedDeck_1.0.0_macos_arm64.dmg](https://github.com/ZikQ-Shmily/SpeedDeck/releases/download/v1.0.0/SpeedDeck_1.0.0_macos_arm64.dmg) |
| **macOS** | Intel（x64 DMG） | [SpeedDeck_1.0.0_macos_x64.dmg](https://github.com/ZikQ-Shmily/SpeedDeck/releases/download/v1.0.0/SpeedDeck_1.0.0_macos_x64.dmg) |
| **Chrome / Edge 插件** | 网页直连扩展（40 KB） | [SpeedDeck_1.0.0_chrome_edge_extension.zip](https://github.com/ZikQ-Shmily/SpeedDeck/releases/download/v1.0.0/SpeedDeck_1.0.0_chrome_edge_extension.zip) |
| **完整性校验** | SHA256 校验清单 | [SHA256SUMS.txt](https://github.com/ZikQ-Shmily/SpeedDeck/releases/download/v1.0.0/SHA256SUMS.txt) |

> **macOS 签名与公证说明**：当前正式版未使用 Apple Developer 付费证书公证，采用标准 ad-hoc 签名打包。首次打开若提示“无法验证开发者”或“已损坏”，请前往「系统设置 → 隐私与安全性」点击“仍要打开”，或在终端执行：
> ```bash
> xattr -dr com.apple.quarantine /Applications/SpeedDeck.app
> ```

---

## 二、CLI 一键测速

一键脚本自动识别操作系统与 CPU 架构，从本项目 GitHub Release 下载原生单文件并在**运行前完成 SHA256 完整性校验**，无需管理员权限。

### Linux / macOS 一键运行

**方式 A（推荐，国内直连免访问 GitHub — 使用你部署好的 Cloudflare Pages 域名）**：

```bash
bash <(curl -fsSL https://<你的CF域名>/install.sh)
```

> 通过 Pages Functions 严格白名单分发本项目的官方 Release 归档、SHA256 校验清单与官方节点表，国内宽带与服务器无需代理即可高速下载并完成 SHA256 完整性校验。

**方式 B（直接从 GitHub Raw 运行）**：

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/ZikQ-Shmily/SpeedDeck/main/scripts/install.sh)
```

透传参数示例（自动优选或按地区/运营商测速）：

```bash
# 按省份/城市/运营商测速
bash <(curl -fsSL https://<你的CF域名>/install.sh) --province 广东 --city 广州 --isp 联通

# 仅安装到本地缓存 / 更新 / 卸载
bash <(curl -fsSL https://<你的CF域名>/install.sh) --install-only
bash <(curl -fsSL https://<你的CF域名>/install.sh) --update
bash <(curl -fsSL https://<你的CF域名>/install.sh) --uninstall
```

### Windows PowerShell 一键运行

```powershell
# 国内直连推荐（替换为你的 Cloudflare Pages 域名）
irm https://<你的CF域名>/install.ps1 | iex

# 或直接从 GitHub Raw 运行
irm https://raw.githubusercontent.com/ZikQ-Shmily/SpeedDeck/main/scripts/install.ps1 | iex
```

带参数运行、更新或卸载：

```powershell
$s = "$env:TEMP\speeddeck-install.ps1"
irm https://raw.githubusercontent.com/ZikQ-Shmily/SpeedDeck/main/scripts/install.ps1 -OutFile $s
& $s --province 广东 --isp 联通
# 更新: & $s -Update
# 卸载: & $s -Uninstall
```

### CLI 独立归档下载

| 平台与架构 | 下载链接 |
|---|---|
| Windows amd64 | [speeddeck_1.0.0_windows_amd64.zip](https://github.com/ZikQ-Shmily/SpeedDeck/releases/download/v1.0.0/speeddeck_1.0.0_windows_amd64.zip) |
| Linux amd64 | [speeddeck_1.0.0_linux_amd64.tar.gz](https://github.com/ZikQ-Shmily/SpeedDeck/releases/download/v1.0.0/speeddeck_1.0.0_linux_amd64.tar.gz) |
| Linux arm64 | [speeddeck_1.0.0_linux_arm64.tar.gz](https://github.com/ZikQ-Shmily/SpeedDeck/releases/download/v1.0.0/speeddeck_1.0.0_linux_arm64.tar.gz) |
| macOS Apple Silicon (arm64) | [speeddeck_1.0.0_darwin_arm64.tar.gz](https://github.com/ZikQ-Shmily/SpeedDeck/releases/download/v1.0.0/speeddeck_1.0.0_darwin_arm64.tar.gz) |
| macOS Intel (amd64) | [speeddeck_1.0.0_darwin_amd64.tar.gz](https://github.com/ZikQ-Shmily/SpeedDeck/releases/download/v1.0.0/speeddeck_1.0.0_darwin_amd64.tar.gz) |

### CLI 参数说明

无参数执行 `speeddeck` 启动交互式菜单；支持任意参数组合：

| 参数 | 说明 |
|---|---|
| `--help` / `--version` | 查看帮助信息 / 软件版本号 |
| `--list` | 列出匹配筛选条件的测速节点 |
| `--province <省份>` | 按省份筛选（如 `--province 广东`） |
| `--city <城市>` | 按城市筛选（如 `--city 广州`） |
| `--isp <运营商>` | 按运营商筛选（电信 / 联通 / 移动 / 广电网 / 教育网） |
| `--name <关键词>` | 按节点名称关键词匹配（如 `--name 广州联通`） |
| `--threads <N>` | 同时设置下载和上传线程数（1-32） |
| `--download-threads <N>` / `--upload-threads <N>` | 分别设置下载/上传线程数 |
| `--duration <秒>` | 测速持续时间（默认 8 秒） |
| `--warmup <秒>` | 预热时间（默认 2 秒，不计入均值和峰值） |
| `--timeout <秒>` | 连接超时时间（默认 5 秒） |
| `--latency-count <N>` | 单节点延迟探测次数（默认 6） |
| `--latency` | 批量 TCP 延迟探测（对全部匹配节点执行） |
| `--concurrency <N>` | 批量延迟并发度（默认 32，范围 1-128） |
| `--download-only` / `--upload-only` | 仅测试下载或仅测试上传 |
| `--unit <单位>` | 速率单位：`mbps`、`gbps`、`mb/s`、`gb/s` |
| `--json` | 仅向标准输出打印合法 JSON，日志与进度输出至标准错误 |
| `--no-color` | 禁用 ANSI 终端色彩（自动兼容 `NO_COLOR`） |
| `--refresh` | 手动刷新官方节点库 |
| `--history` | 查看 SQLite 历史测速记录 |
| `--data-dir <目录>` | 指定本地数据目录 |

退出码：`0` 正常完成，`1` 网络或运行错误，`2` 参数或节点筛选无匹配，`130` 用户按 `Ctrl+C` 取消。

---

## 三、Cloudflare Pages 免费网页部署（0 服务器流量）

SpeedDeck 网页版是 **100% 纯静态前端应用**（内嵌静态官方节点快照 `/nodes.json` 与 40 KB Chrome / Edge 直连扩展 `/extension/speeddeck-extension.zip`），无需任何 VPS 或后端服务，可直接免费托管到 **Cloudflare Pages**（也兼容 GitHub Pages / Vercel / Netlify）。

### 1. 一键连接 Cloudflare Pages

1. 登录 [Cloudflare Dashboard](https://dash.cloudflare.com/) → **Workers & Pages** → **Create** → **Pages** → **Connect to Git**。
2. 选择仓库 `ZikQ-Shmily/SpeedDeck`。
3. 填写以下构建配置：
   - **Production branch**：`main`
   - **Build command**：`npm --prefix frontend ci && npm --prefix frontend run build`
   - **Build output directory**：`frontend/dist`
   - **Environment variable**（推荐）：`NODE_VERSION=22`
4. 点击 **Save and Deploy**，部署完成后即可通过 `https://<项目>.pages.dev` 或绑定的自定义域名直接访问。

### 2. 启用浏览器直连测速（30 秒一次性配置）

由于官方测速节点运行在纯 HTTP 且未开启浏览器 CORS 头，公网 HTTPS 网页通过极简 **40 KB Chrome / Edge MV3 直连插件**完成直连测速（测速流量 **100% 由浏览器直连官方节点，不经过任何服务器**）：

1. 打开你部署好的 Cloudflare Pages 网页，点击顶部「**下载直连插件 (.zip)**」并解压。
2. 在 Chrome / Edge 打开 `chrome://extensions`（或 `edge://extensions`），开启右上角「**开发者模式**」。
3. 点击「**加载已解压的扩展程序**」，选择刚解压的 `speeddeck-extension` 文件夹，回到网页点击「**重新检测插件**」或刷新页面即可：
   - 自动识别你当前的省份、城市与运营商；
   - 自动在全部官方节点中优选最低延迟节点（支持故障自动切换）；
   - 一键开始双向测速或全量节点批量延迟探测。

> **安全白名单说明**：直连插件仅在声明 `<meta name="speeddeck-app" content="1">` 的页面激活，且内部严格校验目标地址必须属于 `ZikQ-Shmily/speedtaier-ios` 官方公网节点白名单，绝不访问内网、回环或任意第三方地址。

---

## 节点库来源与自动更新机制

- **唯一官方节点数据源**：[`https://github.com/ZikQ-Shmily/speedtaier-ios`](https://github.com/ZikQ-Shmily/speedtaier-ios)
- **JSON 直链**：`https://raw.githubusercontent.com/ZikQ-Shmily/speedtaier-ios/main/serverlist_decrypted.json`

### 更新与安全校验流程

1. 程序启动优先加载本地有效缓存（无缓存则加载编译期内置快照），不阻塞界面启动。
2. 后台默认每 **6 小时**发送带 `If-None-Match`（ETag）与 `If-Modified-Since` 的条件请求；未变更时不重复写入磁盘。
3. 新节点表下载后先完成全量校验：JSON 合法性、必填字段、有效端口范围（1–65535）、公网 IP 校验（拦截私有/回环/链路本地/CGNAT 地址）、重复节点去重、数量骤变阈值与大规模地址变动检测。
4. 仅当全部校验通过时才原子落盘并保留上一份缓存支持回滚；异常时保留上一份有效节点库并向用户说明原因。

---

## 本地编译说明

环境要求：Rust 1.85+（推荐最新 stable）、Node.js 22+、Python 3。

```bash
git clone https://github.com/ZikQ-Shmily/SpeedDeck.git
cd SpeedDeck

# 1. 打包浏览器直连扩展并构建共用前端（输出即 Cloudflare Pages 静态目录 frontend/dist）
python3 scripts/pack_extension.py
npm --prefix frontend ci
npm --prefix frontend run build

# 2. 编译 CLI
cargo build --release --bin speeddeck

# 3. 运行全套 Rust 与前端/扩展测试
cargo test --workspace
npm --prefix frontend run test

# 4. 编译桌面客户端（需先安装 cargo install tauri-cli --version "^2"）
cd desktop/src-tauri && cargo tauri build
```

---

## 常见问题

- **Q：Cloudflare Pages 网页版测速会消耗 Cloudflare 流量或经过我的服务器吗？**
  A：**完全不会（0 服务器流量）。** Cloudflare Pages 仅托管几十 KB 的静态网页与节点清单，测速时的下载、上传与延迟探测全部由浏览器通过直连插件直接连向官方测速节点。
- **Q：为什么桌面版和网页版一打开就能自动选好节点，而不需要手动一个个试？**
  A：SpeedDeck 内置了自动优选引擎：启动时识别当前出口的省份、城市与运营商，优先从同城/同省/同运营商候选节点（并保留跨省同运营商容灾候选）并发测速选出延迟最低的可用节点；如节点临时繁忙还会自动切换到备用候选节点。你也可以随时在「测速节点」页面手动指定任意节点。
- **Q：节点库数量会自动更新吗？批量测延迟能支持多少节点？**
  A：节点数量随上游官方节点库实时动态变化，客户端与网页端均不写死数量；批量延迟使用有限并发队列配合虚拟滚动列表，可平滑处理当前全部节点及未来更大规模节点库。
- **Q：为什么 macOS 首次打开 DMG 内的应用提示“无法验证开发者”？**
  A：本开源项目当前未购买付费 Apple Developer 证书，使用标准 ad-hoc 签名打包；在系统「隐私与安全性」中放行或执行 `xattr -dr com.apple.quarantine /Applications/SpeedDeck.app` 即可正常运行。

---

## 隐私声明

- SpeedDeck 桌面端与 CLI 仅在本地 SQLite 保存历史与设置，Cloudflare Pages 网页版仅在用户本机浏览器 `localStorage` 保存历史与收藏，**不收集、不上报任何测速日志**。
- 导出 PNG 测速结果图、CSV 与 JSON 时默认隐藏敏感 IP 信息。

---

## 开源许可证

本项目基于 [MIT License](LICENSE) 开源。

---

## 参考项目与致谢

SpeedDeck 全部代码均为独立实现，设计过程中参考了以下优秀开源社区项目的架构思路与实践经验，特此致谢：

- [`yssite/qqwc-pc`](https://github.com/yssite/qqwc-pc)（GPL-3.0）— 桌面客户端架构与自动归属地匹配思路参考
- [`transflo/speedtaier`](https://github.com/transflo/speedtaier) — 命令行交互测速体验参考
- [`ZikQ-Shmily/speedtaier-ios`](https://github.com/ZikQ-Shmily/speedtaier-ios) — 独立自动维护的唯一官方测速节点数据源
