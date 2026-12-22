<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { api, isTauriRuntime } from '../api/client';
import type { UpdateCheckResult, UpdateProgressEvent } from '../api/types';
import AppIcon from '../components/AppIcon.vue';
import { appStore, notify } from '../stores/app';

const checking = ref(false);
const installing = ref(false);
const updateResult = ref<UpdateCheckResult | null>(appStore.availableUpdate);
const updateProgress = ref<UpdateProgressEvent | null>(null);
const updateError = ref<string | null>(null);
let unsubProgress: (() => void) | null = null;

const isDesktop = computed(() => isTauriRuntime());

watch(
  () => appStore.availableUpdate,
  (val) => {
    if (val && !updateResult.value) {
      updateResult.value = val;
    }
  }
);

onMounted(() => {
  unsubProgress = api.subscribeUpdateProgress((ev) => {
    updateProgress.value = ev;
  });
});

onBeforeUnmount(() => {
  unsubProgress?.();
  unsubProgress = null;
});

async function checkUpdate() {
  checking.value = true;
  updateError.value = null;
  try {
    const res = await api.checkUpdate();
    updateResult.value = res;
    appStore.availableUpdate = res.has_update ? res : null;
    notify(res.message, res.has_update ? 'info' : 'success');
  } catch (e) {
    notify(e instanceof Error ? e.message : '检查更新失败', 'error');
  } finally {
    checking.value = false;
  }
}

async function installNow() {
  if (!updateResult.value?.latest_version || installing.value) return;
  installing.value = true;
  updateError.value = null;
  updateProgress.value = {
    stage: 'preparing',
    pct: 2,
    downloaded_bytes: 0,
    total_bytes: 0,
    message: `正在准备更新至 ${updateResult.value.latest_version}...`,
  };
  try {
    await api.installUpdate(updateResult.value.latest_version);
    notify('更新安装已就绪，正在自动重启 SpeedDeck...', 'success');
  } catch (e) {
    const msg = e instanceof Error ? e.message : String(e || '应用内更新失败');
    updateError.value = msg;
    notify(msg, 'error');
    installing.value = false;
  }
}

async function openExternal(url: string) {
  try {
    await api.openExternalUrl(url);
  } catch (e) {
    notify(e instanceof Error ? e.message : '无法打开外部链接', 'error');
  }
}
</script>

<template>
  <div class="about-page">
    <div class="page-header">
      <div>
        <h1 class="page-title">关于 SpeedDeck</h1>
        <p class="page-subtitle">开源、轻量、无广告、跨平台的网络测速工具</p>
      </div>
    </div>

    <div class="card hero-card">
      <img src="/logo.svg" alt="SpeedDeck Logo" class="hero-logo" />
      <div class="hero-meta">
        <div class="badges">
          <span class="badge badge-info mono">v{{ appStore.systemInfo?.version ?? '1.0.2' }}</span>
          <span class="badge">MIT License</span>
          <span class="badge">
            {{ isDesktop ? '桌面客户端 (Tauri 2)' : 'Cloudflare Pages 纯静态网页版 (浏览器直连)' }}
          </span>
        </div>
        <p class="desc">
          SpeedDeck（测速台）基于 Rust 统一测速核心构建，提供 Windows / macOS 桌面客户端、跨平台 CLI 命令行与 Cloudflare Pages 纯静态直连网页版，支持自动识别地区与运营商优选节点、全量节点并发延迟探测与精准双向测速。
        </p>
        <div class="hero-actions">
          <button
            type="button"
            class="btn btn-primary"
            :disabled="checking || installing"
            @click="checkUpdate"
          >
            <AppIcon name="refresh" :size="15" />
            {{ checking ? '正在检查...' : '检查更新' }}
          </button>
          <button
            type="button"
            class="btn"
            @click="openExternal('https://github.com/ZikQ-Shmily/SpeedDeck')"
          >
            <AppIcon name="external" :size="15" />
            GitHub 项目主页
          </button>
        </div>

        <div v-if="updateResult" class="update-box">
          <div class="update-box-row">
            <span class="update-msg">{{ updateResult.message }}</span>
            <div class="update-box-actions">
              <button
                v-if="updateResult.has_update && isDesktop && updateResult.can_auto_update !== false"
                type="button"
                class="btn btn-primary btn-sm"
                :disabled="installing"
                @click="installNow"
              >
                <AppIcon name="download" :size="14" />
                {{ installing ? '正在更新...' : `立即更新并重启 (${updateResult.latest_version})` }}
              </button>
              <button
                v-if="updateResult.has_update"
                type="button"
                class="btn btn-sm"
                :disabled="installing"
                @click="openExternal(updateResult.release_url)"
              >
                <AppIcon name="external" :size="14" />
                前往下载 {{ updateResult.latest_version }}
              </button>
            </div>
          </div>

          <div v-if="installing && updateProgress" class="update-progress">
            <div class="update-progress-head">
              <span>{{ updateProgress.message }}</span>
              <span class="mono">{{ Math.round(updateProgress.pct) }}%</span>
            </div>
            <div class="update-bar-track">
              <div
                class="update-bar-fill"
                :style="{ width: `${Math.min(100, Math.max(2, updateProgress.pct))}%` }"
              ></div>
            </div>
          </div>

          <div v-if="updateError" class="update-error">
            {{ updateError }}
          </div>
        </div>
      </div>
    </div>

    <div class="info-grid">
      <div class="card info-card">
        <h3>节点数据源</h3>
        <p>唯一指定节点库由 <strong>ZikQ-Shmily/speedtaier-ios</strong> 维护，每 6 小时自动更新，启动优先使用本地有效缓存，异常时自动回退并支持手动回滚。</p>
        <code class="mono url-box">
          {{ appStore.systemInfo?.node_source_url }}
        </code>
      </div>

      <div class="card info-card">
        <h3>隐私与独立声明</h3>
        <ul>
          <li>所有测速记录仅保存在本地（桌面端与 CLI 使用本地 SQLite，网页版使用浏览器 localStorage），绝不向第三方上报测速日志。</li>
          <li>导出测速图片、CSV 与 JSON 时默认隐藏敏感 IP 信息。</li>
          <li>本项目为独立开源工具，与任何官方测速机构无隶属、授权或背书关系。</li>
          <li>
            完整隐私说明请查看
            <a
              href="https://speeddeck.chaji.de/privacy.html"
              target="_blank"
              rel="noopener noreferrer"
              @click.prevent="openExternal('https://speeddeck.chaji.de/privacy.html')"
            >
              隐私政策（Privacy Policy）
            </a>
            。
          </li>
        </ul>
      </div>

      <div class="card info-card">
        <h3>开源协议与参考致谢</h3>
        <p>SpeedDeck 基于 <strong>MIT License</strong> 独立编写并开源。设计过程中参考了以下社区项目的工程思路与功能经验：</p>
        <ul>
          <li><code>yssite/qqwc-pc</code> (GPL-3.0) — 桌面端架构与交互设计参考</li>
          <li><code>transflo/speedtaier</code> — 命令行测速交互体验参考</li>
          <li><code>ZikQ-Shmily/speedtaier-ios</code> — 独立维护的官方测速节点数据源</li>
        </ul>
      </div>
    </div>
  </div>
</template>

<style scoped>
.about-page {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.hero-card {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.hero-logo {
  height: 62px;
  width: auto;
  align-self: flex-start;
}

.badges {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 10px;
}

.desc {
  margin: 0 0 14px;
  color: var(--text-secondary);
  max-width: 760px;
}

.hero-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
}

.update-box {
  margin-top: 12px;
  padding: 12px 14px;
  border-radius: var(--radius-sm);
  background: var(--bg-surface-muted);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: 10px;
  font-size: 13px;
}

.update-box-row {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  align-items: center;
  justify-content: space-between;
}

.update-msg {
  font-weight: 500;
  color: var(--text-primary);
}

.update-box-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
}

.btn-sm {
  padding: 5px 11px;
  font-size: 12.5px;
}

.update-progress {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.update-progress-head {
  display: flex;
  justify-content: space-between;
  font-size: 12px;
  color: var(--text-secondary);
}

.update-bar-track {
  height: 7px;
  border-radius: 999px;
  background: var(--border-subtle);
  overflow: hidden;
}

.update-bar-fill {
  height: 100%;
  border-radius: 999px;
  background: linear-gradient(90deg, var(--accent-primary), var(--accent-download));
  transition: width 0.2s ease-out;
}

.update-error {
  font-size: 12.5px;
  color: var(--accent-danger);
}

.info-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
  gap: 16px;
}

.info-card h3 {
  margin: 0 0 10px;
  font-size: 15px;
}

.info-card p,
.info-card li {
  color: var(--text-secondary);
  font-size: 13.5px;
}

.info-card ul {
  margin: 8px 0 0;
  padding-left: 18px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.url-box {
  display: block;
  margin-top: 8px;
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  background: var(--bg-surface-muted);
  border: 1px solid var(--border-subtle);
  font-size: 11.5px;
  word-break: break-all;
}
</style>
