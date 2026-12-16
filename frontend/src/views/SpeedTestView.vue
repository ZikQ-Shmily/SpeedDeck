<script setup lang="ts">
import { computed } from 'vue';
import { api, isTauriRuntime } from '../api/client';
import type { SpeedPhase, SpeedUnit } from '../api/types';
import AppIcon from '../components/AppIcon.vue';
import SpeedChart from '../components/SpeedChart.vue';
import SpeedGauge from '../components/SpeedGauge.vue';
import {
  appStore,
  checkExtensionNow,
  getSelectedNode,
  notify,
  runAutoSelectNode,
  startActiveSpeedTest,
  stopActiveSpeedTest,
} from '../stores/app';
import { renderResultCardPng, triggerFileDownload } from '../utils/exportCard';
import { formatBytes, formatSpeedValue, SPEED_UNITS, unitLabel } from '../utils/format';

const isWebWithoutExt = computed(() => !isTauriRuntime() && !appStore.extensionReady);

const activeNode = computed(() => {
  if (appStore.speedTask?.running) return appStore.speedTask.node;
  return getSelectedNode();
});

const isRunning = computed(() => Boolean(appStore.speedTask?.running));

const currentPhase = computed<SpeedPhase | 'idle'>(() => {
  return appStore.speedTask?.phase ?? 'idle';
});

const displayUnit = computed<SpeedUnit>({
  get: () => appStore.settings.speed_unit,
  set: (val) => {
    appStore.settings.speed_unit = val;
    api.saveSettings(appStore.settings).catch(() => {});
  },
});

const gaugeMbps = computed(() => {
  const t = appStore.speedTask;
  if (!t) return 0;
  if (t.running) return t.current_mbps;
  if (t.phase === 'completed') {
    return t.download_avg_mbps > 0 ? t.download_avg_mbps : t.upload_avg_mbps;
  }
  return 0;
});

const steps: { key: SpeedPhase; label: string }[] = [
  { key: 'preparing', label: '准备' },
  { key: 'latency', label: '延迟' },
  { key: 'download', label: '下载' },
  { key: 'upload', label: '上传' },
  { key: 'completed', label: '完成' },
];

const activeStepIndex = computed(() => {
  const idx = steps.findIndex((s) => s.key === currentPhase.value);
  return idx;
});

async function startTest() {
  if (!appStore.nodes.length) {
    notify('暂无可用测速节点，请先刷新节点库', 'error');
    return;
  }
  try {
    await startActiveSpeedTest();
  } catch (e) {
    notify(e instanceof Error ? e.message : '启动测速失败', 'error');
  }
}

async function autoPickNode() {
  await runAutoSelectNode(true, false);
}

async function stopTest() {
  try {
    await stopActiveSpeedTest();
  } catch (e) {
    notify(e instanceof Error ? e.message : '停止测速失败', 'error');
  }
}

function goNodes() {
  appStore.activeTab = 'nodes';
}

function exportPng() {
  const res = appStore.speedTask?.result;
  if (!res) return;
  try {
    const dataUrl = renderResultCardPng(
      res,
      appStore.settings.speed_unit,
      appStore.settings.hide_ip_in_export
    );
    const stamp = res.created_at.replace(/[:.]/g, '-').slice(0, 19);
    triggerFileDownload(dataUrl, `SpeedDeck_${res.node.name}_${stamp}.png`);
    notify('已导出测速结果图片', 'success');
  } catch (e) {
    notify(e instanceof Error ? e.message : '图片导出失败', 'error');
  }
}
</script>

<template>
  <div class="speed-page">
    <div class="page-header">
      <div>
        <h1 class="page-title">网络测速</h1>
        <p class="page-subtitle">单节点精准双向测速 · 支持实时仪表盘、滑动窗口采样与结果卡片导出</p>
      </div>
      <div class="header-actions">
        <div class="unit-switch" role="group" aria-label="速率单位">
          <button
            v-for="u in SPEED_UNITS"
            :key="u.value"
            type="button"
            class="unit-btn"
            :class="{ active: displayUnit === u.value }"
            @click="displayUnit = u.value"
          >
            {{ u.label }}
          </button>
        </div>
      </div>
    </div>

    <!-- Direct Extension Setup Card (shown in Web mode when Chrome/Edge extension not yet loaded) -->
    <div v-if="isWebWithoutExt" class="card ext-setup-card">
      <div class="ext-setup-head">
        <div>
          <h3>启用浏览器直连测速（0 流量经过服务器）</h3>
          <p class="ext-setup-desc">
            官方测速节点未开放浏览器 CORS/HTTPS，因此公网网页通过极简 <strong>40 KB Chrome / Edge 直连插件</strong>由你的浏览器直接连接官方节点测速，站点仅托管静态页面，不消耗任何服务器流量。
          </p>
        </div>
        <div class="ext-setup-actions">
          <a href="/extension/speeddeck-extension.zip" download class="btn btn-primary">
            <AppIcon name="download" :size="15" />
            下载直连插件 (.zip)
          </a>
          <button
            type="button"
            class="btn"
            :disabled="appStore.checkingExtension"
            @click="checkExtensionNow"
          >
            <AppIcon name="refresh" :size="15" />
            {{ appStore.checkingExtension ? '检测中...' : '重新检测插件' }}
          </button>
        </div>
      </div>
      <ol class="ext-steps">
        <li>点击上方按钮下载并解压 <code>speeddeck-extension.zip</code>。</li>
        <li>在 Chrome / Edge 地址栏打开 <code>chrome://extensions</code>（或 <code>edge://extensions</code>），开启右上角「开发者模式」。</li>
        <li>点击「加载已解压的扩展程序」，选择刚解压的 <code>speeddeck-extension</code> 文件夹，随后点击「重新检测插件」或刷新本页即可直接测速。</li>
      </ol>
    </div>

    <!-- Node Selector Strip with Auto-Selection -->
    <div class="card card-compact node-strip">
      <div class="node-strip-info" v-if="activeNode">
        <div class="node-strip-title">
          <AppIcon name="server" :size="17" />
          <span class="badge" :class="appStore.autoNodeMode ? 'badge-ok' : 'badge-warn'">
            {{ appStore.autoSelecting ? '自动优选节点中...' : appStore.autoNodeMode ? '自动优选' : '手动指定' }}
          </span>
          <span class="node-name">{{ activeNode.name }}</span>
          <span class="badge badge-info">{{ activeNode.province }} · {{ activeNode.city }}</span>
          <span class="badge">{{ activeNode.isp }}</span>
        </div>
        <div class="node-strip-sub mono">
          {{ activeNode.ip }}:{{ activeNode.port }}
          <template v-if="appStore.batchResults[activeNode.id]?.latency_ms != null">
            · 探测延迟 {{ appStore.batchResults[activeNode.id].latency_ms?.toFixed(1) }} ms
          </template>
          <template v-if="appStore.autoNodeMode && appStore.autoCandidates.length > 1">
            · 已就绪 {{ appStore.autoCandidates.length }} 个自动容灾候选节点
          </template>
        </div>
      </div>
      <div v-else class="node-strip-info">正在加载节点数据...</div>
      <div class="node-strip-actions">
        <button
          type="button"
          class="btn"
          :disabled="isRunning || appStore.autoSelecting || isWebWithoutExt"
          @click="autoPickNode"
        >
          <AppIcon name="refresh" :size="15" />
          {{ appStore.autoSelecting ? '优选中...' : '自动优选节点' }}
        </button>
        <button type="button" class="btn" :disabled="isRunning" @click="goNodes">
          <AppIcon name="nodes" :size="15" />
          手动更换
        </button>
      </div>
    </div>

    <!-- Main Dashboard Grid -->
    <div class="dashboard-grid">
      <!-- Left: Gauge + Controls + Phase Stepper -->
      <div class="card gauge-panel">
        <SpeedGauge
          :mbps="gaugeMbps"
          :unit="displayUnit"
          :phase="currentPhase"
          :progress-pct="appStore.speedTask?.progress_pct ?? 0"
        />

        <!-- Stage Stepper -->
        <div class="stepper">
          <div
            v-for="(s, idx) in steps"
            :key="s.key"
            class="step-item"
            :class="{
              done: activeStepIndex > idx || currentPhase === 'completed',
              active: activeStepIndex === idx && currentPhase !== 'completed',
            }"
          >
            <span class="step-dot"></span>
            <span>{{ s.label }}</span>
          </div>
        </div>

        <!-- Primary Action Buttons -->
        <div class="control-row">
          <button
            v-if="!isRunning"
            type="button"
            class="btn btn-primary btn-lg"
            :disabled="!activeNode"
            @click="startTest"
          >
            <AppIcon name="play" :size="16" />
            {{ appStore.speedTask?.result ? '重新测速' : '开始测速' }}
          </button>
          <button v-else type="button" class="btn btn-danger btn-lg" @click="stopTest">
            <AppIcon name="stop" :size="16" />
            停止测速
          </button>

          <button
            v-if="appStore.speedTask?.result && !isRunning"
            type="button"
            class="btn btn-lg"
            @click="exportPng"
          >
            <AppIcon name="image" :size="16" />
            导出结果图
          </button>
        </div>

        <div v-if="appStore.speedTask?.error && !isRunning" class="error-strip">
          {{ appStore.speedTask.error }}
        </div>

        <div v-if="appStore.speedTask" class="traffic-strip">
          <span>
            消耗流量：
            <strong class="mono">
              {{ formatBytes((appStore.speedTask.bytes_downloaded || 0) + (appStore.speedTask.bytes_uploaded || 0)) }}
            </strong>
          </span>
          <span v-if="appStore.speedTask.result">
            耗时：<strong class="mono">{{ appStore.speedTask.result.duration_secs.toFixed(1) }} s</strong>
          </span>
        </div>
      </div>

      <!-- Right: 4 KPI Cards + Live Chart -->
      <div class="metrics-col">
        <div class="kpi-grid">
          <div class="card kpi-card">
            <div class="kpi-head">
              <span class="kpi-label">下载速度</span>
              <AppIcon name="download" :size="16" class="icon-dl" />
            </div>
            <div class="kpi-val mono">
              {{ formatSpeedValue(appStore.speedTask?.download_avg_mbps ?? 0, displayUnit) }}
              <span class="kpi-unit">{{ unitLabel(displayUnit) }}</span>
            </div>
            <div class="kpi-sub mono">
              峰值 {{ formatSpeedValue(appStore.speedTask?.download_peak_mbps ?? 0, displayUnit) }} {{ unitLabel(displayUnit) }}
            </div>
          </div>

          <div class="card kpi-card">
            <div class="kpi-head">
              <span class="kpi-label">上传速度</span>
              <AppIcon name="upload" :size="16" class="icon-ul" />
            </div>
            <div class="kpi-val mono">
              {{ formatSpeedValue(appStore.speedTask?.upload_avg_mbps ?? 0, displayUnit) }}
              <span class="kpi-unit">{{ unitLabel(displayUnit) }}</span>
            </div>
            <div class="kpi-sub mono">
              峰值 {{ formatSpeedValue(appStore.speedTask?.upload_peak_mbps ?? 0, displayUnit) }} {{ unitLabel(displayUnit) }}
            </div>
          </div>

          <div class="card kpi-card">
            <div class="kpi-head">
              <span class="kpi-label">
                {{ appStore.speedTask?.latency?.probe_method === 'http_rtt' ? '直连平均延迟' : 'TCP 平均延迟' }}
              </span>
              <AppIcon name="clock" :size="16" class="icon-lat" />
            </div>
            <div class="kpi-val mono">
              {{ appStore.speedTask?.latency?.avg_ms != null ? appStore.speedTask.latency.avg_ms.toFixed(1) : '--' }}
              <span class="kpi-unit">ms</span>
            </div>
            <div class="kpi-sub mono">
              <template v-if="appStore.speedTask?.latency?.min_ms != null">
                最小 {{ appStore.speedTask.latency.min_ms.toFixed(1) }} / 最大 {{ appStore.speedTask.latency.max_ms?.toFixed(1) }} ms
              </template>
              <template v-else>{{ appStore.systemInfo?.runtime_mode === 'web' ? '浏览器直连 HTTP RTT' : 'TCP 握手 RTT 测量' }}</template>
            </div>
          </div>

          <div class="card kpi-card">
            <div class="kpi-head">
              <span class="kpi-label">网络抖动</span>
              <AppIcon name="activity" :size="16" class="icon-jit" />
            </div>
            <div class="kpi-val mono">
              {{ appStore.speedTask?.latency?.jitter_ms != null ? appStore.speedTask.latency.jitter_ms.toFixed(1) : '--' }}
              <span class="kpi-unit">ms</span>
            </div>
            <div class="kpi-sub mono">
              <template v-if="appStore.speedTask?.latency">
                探测失败率 {{ appStore.speedTask.latency.tcp_fail_rate_pct.toFixed(1) }}% ({{ appStore.speedTask.latency.failed }}/{{ appStore.speedTask.latency.sent }})
              </template>
              <template v-else>未冒充 ICMP 丢包率</template>
            </div>
          </div>
        </div>

        <div class="card chart-panel">
          <SpeedChart :samples="appStore.speedTask?.samples ?? []" :unit="displayUnit" />
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.speed-page {
  display: flex;
  flex-direction: column;
  gap: 12px;
  height: 100%;
  min-height: 520px;
}

.speed-page .page-header {
  margin-bottom: 0;
  flex-shrink: 0;
}

.unit-switch {
  display: inline-flex;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  padding: 3px;
  gap: 2px;
}

.unit-btn {
  border: none;
  background: transparent;
  padding: 4px 10px;
  border-radius: 6px;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--text-muted);
  cursor: pointer;
}

.unit-btn.active {
  background: var(--accent-primary);
  color: #ffffff;
}

.node-strip {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.node-strip-actions {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}

.ext-setup-card {
  border-color: rgba(14, 165, 233, 0.45);
  background: linear-gradient(135deg, rgba(14, 165, 233, 0.08), rgba(99, 102, 241, 0.05));
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.ext-setup-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 14px;
  flex-wrap: wrap;
}

.ext-setup-head h3 {
  margin: 0 0 6px;
  font-size: 15.5px;
}

.ext-setup-desc {
  margin: 0;
  font-size: 13px;
  color: var(--text-secondary);
  max-width: 680px;
  line-height: 1.55;
}

.ext-setup-actions {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
  align-items: center;
}

.ext-setup-actions a.btn {
  text-decoration: none;
}

.ext-steps {
  margin: 0;
  padding-left: 20px;
  font-size: 12.5px;
  color: var(--text-secondary);
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.ext-steps code {
  padding: 1px 6px;
  border-radius: 5px;
  background: var(--bg-surface-muted);
  border: 1px solid var(--border-subtle);
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  font-size: 12px;
}

.node-strip-title {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.node-name {
  font-size: 15.5px;
  font-weight: 700;
}

.node-strip-sub {
  margin-top: 4px;
  font-size: 12px;
  color: var(--text-muted);
}

.dashboard-grid {
  display: grid;
  grid-template-columns: 300px 1fr;
  gap: 14px;
  align-items: stretch;
  flex: 1;
  min-height: 0;
}

.gauge-panel {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 14px;
  padding: 18px 18px;
}

.stepper {
  display: flex;
  align-items: center;
  justify-content: space-between;
  width: 100%;
  padding: 0 6px;
}

.step-item {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 5px;
  font-size: 11.5px;
  color: var(--text-muted);
}

.step-dot {
  width: 9px;
  height: 9px;
  border-radius: 999px;
  background: var(--border-strong);
}

.step-item.active {
  color: var(--accent-primary);
  font-weight: 600;
}

.step-item.active .step-dot {
  background: var(--accent-primary);
  box-shadow: 0 0 0 4px rgba(14, 165, 233, 0.22);
}

.step-item.done {
  color: var(--accent-download);
}

.step-item.done .step-dot {
  background: var(--accent-download);
}

.control-row {
  display: flex;
  gap: 10px;
  flex-wrap: wrap;
  justify-content: center;
}

.error-strip {
  width: 100%;
  padding: 8px 12px;
  border-radius: var(--radius-sm);
  background: rgba(239, 68, 68, 0.1);
  border: 1px solid rgba(239, 68, 68, 0.3);
  color: var(--accent-danger);
  font-size: 12.5px;
  text-align: center;
}

.traffic-strip {
  display: flex;
  gap: 16px;
  font-size: 12px;
  color: var(--text-muted);
}

.metrics-col {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-height: 0;
}

.kpi-grid {
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  gap: 12px;
  flex-shrink: 0;
}

.kpi-card {
  padding: 14px 16px;
}

.kpi-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 6px;
}

.kpi-label {
  font-size: 13px;
  color: var(--text-muted);
  font-weight: 500;
}

.kpi-val {
  font-size: 26px;
  font-weight: 700;
  line-height: 1.2;
}

.kpi-unit {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-muted);
  margin-left: 4px;
}

.kpi-sub {
  margin-top: 4px;
  font-size: 12px;
  color: var(--text-muted);
}

.icon-dl {
  color: var(--accent-download);
}

.icon-ul {
  color: var(--accent-upload);
}

.icon-lat {
  color: var(--accent-primary);
}

.icon-jit {
  color: var(--accent-warning);
}

.chart-panel {
  flex: 1;
  min-height: 175px;
  display: flex;
  flex-direction: column;
  padding: 16px 18px;
}

@media (max-width: 860px) {
  .speed-page {
    height: auto;
    min-height: 0;
  }
  .dashboard-grid {
    grid-template-columns: 1fr;
  }
}

@media (max-width: 600px) {
  .kpi-grid {
    grid-template-columns: 1fr;
  }
}
</style>
