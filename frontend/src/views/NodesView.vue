<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { api } from '../api/client';
import type { LatencySortOrder, NodeItem } from '../api/types';
import AppIcon from '../components/AppIcon.vue';
import NodeTable from '../components/NodeTable.vue';
import { appStore, notify, selectNode, startActiveSpeedTest } from '../stores/app';
import { formatDateTime, sortNodesByLatency } from '../utils/format';

const tabMode = ref<'all' | 'favorites'>('all');
const selectedProvince = ref('');
const selectedCity = ref('');
const selectedIsp = ref('');
const keyword = ref('');
const sortOrder = ref<LatencySortOrder>('none');
const refreshing = ref(false);

const provinces = computed(() => appStore.nodeMeta?.provinces ?? []);
const isps = computed(() => appStore.nodeMeta?.isps ?? []);

const cities = computed(() => {
  const set = new Set<string>();
  for (const n of appStore.nodes) {
    if (!selectedProvince.value || n.province === selectedProvince.value) {
      set.add(n.city);
    }
  }
  return Array.from(set).sort((a, b) => a.localeCompare(b, 'zh-CN'));
});

watch(selectedProvince, () => {
  if (selectedCity.value && !cities.value.includes(selectedCity.value)) {
    selectedCity.value = '';
  }
});

const filteredNodes = computed(() => {
  const kw = keyword.value.trim().toLowerCase();
  const list = appStore.nodes.filter((n) => {
    if (tabMode.value === 'favorites' && !appStore.favorites.has(n.id)) return false;
    if (selectedProvince.value && n.province !== selectedProvince.value) return false;
    if (selectedCity.value && n.city !== selectedCity.value) return false;
    if (selectedIsp.value && n.isp !== selectedIsp.value) return false;
    if (kw) {
      const hay = `${n.name} ${n.province} ${n.city} ${n.isp} ${n.ip} ${n.port}`.toLowerCase();
      if (!hay.includes(kw)) return false;
    }
    return true;
  });
  return sortNodesByLatency(list, appStore.batchResults, sortOrder.value);
});

const batchRunning = computed(() => Boolean(appStore.batchTask?.running));

const batchPct = computed(() => {
  const b = appStore.batchTask;
  if (!b || b.total <= 0) return 0;
  return Math.min(100, Math.round((b.completed / b.total) * 100));
});

const sourceModeLabel = computed(() => {
  switch (appStore.nodeMeta?.source_mode) {
    case 'online':
      return '在线最新';
    case 'cached':
      return '本地缓存';
    default:
      return '内置快照';
  }
});

async function handleRefresh() {
  refreshing.value = true;
  try {
    const out = await api.refreshNodes(true);
    const payload = await api.getNodes();
    appStore.nodes = payload.nodes;
    appStore.nodeMeta = payload.meta;
    notify(out.message, 'success');
  } catch (e) {
    notify(e instanceof Error ? e.message : '刷新节点库失败', 'error');
  } finally {
    refreshing.value = false;
  }
}

async function handleRollback() {
  try {
    const payload = await api.rollbackNodes();
    appStore.nodes = payload.nodes;
    appStore.nodeMeta = payload.meta;
    notify(`已回滚至上一份有效节点库（${payload.nodes.length} 个节点）`, 'success');
  } catch (e) {
    notify(e instanceof Error ? e.message : '回滚失败', 'error');
  }
}

async function handleToggleFavorite(nodeId: string) {
  try {
    const res = await api.toggleFavorite(nodeId);
    if (res.favorite) {
      appStore.favorites.add(nodeId);
    } else {
      appStore.favorites.delete(nodeId);
    }
  } catch (e) {
    notify(e instanceof Error ? e.message : '更新收藏失败', 'error');
  }
}

/**
 * Starts batch latency testing on all currently matching nodes directly from reactive state.
 */
async function startBatchProbe() {
  const targets = filteredNodes.value;
  if (!targets.length) {
    notify('当前筛选结果为空，没有可测试的节点', 'error');
    return;
  }
  const hasFilter =
    tabMode.value === 'favorites' ||
    Boolean(selectedProvince.value) ||
    Boolean(selectedCity.value) ||
    Boolean(selectedIsp.value) ||
    Boolean(keyword.value.trim());

  const ids = hasFilter ? targets.map((n) => n.id) : null;
  try {
    await api.startBatchLatency(ids, appStore.settings.test_config.batch_concurrency);
    if (sortOrder.value === 'none') {
      sortOrder.value = 'asc';
    }
  } catch (e) {
    notify(e instanceof Error ? e.message : '启动批量测延迟失败', 'error');
  }
}

async function stopBatchProbe() {
  try {
    await api.stopBatchLatency();
    notify('已请求停止批量延迟任务', 'info');
  } catch (e) {
    notify(e instanceof Error ? e.message : '停止任务失败', 'error');
  }
}

function onSelectNode(node: NodeItem) {
  selectNode(node.id, true);
}

async function onTestSingleNode(node: NodeItem) {
  selectNode(node.id, true);
  appStore.activeTab = 'speedtest';
  try {
    await startActiveSpeedTest(node);
  } catch (e) {
    notify(e instanceof Error ? e.message : '启动测速失败', 'error');
  }
}
</script>

<template>
  <div class="nodes-page">
    <div class="page-header">
      <div>
        <h1 class="page-title">测速节点</h1>
        <p class="page-subtitle">
          全量节点并发延迟探测 · 虚拟滚动列表 · 官方节点源自动同步与回滚保护
        </p>
      </div>
      <div class="header-btns">
        <button
          v-if="appStore.nodeMeta?.can_rollback"
          type="button"
          class="btn"
          @click="handleRollback"
        >
          <AppIcon name="rollback" :size="15" />
          回滚节点库
        </button>
        <button type="button" class="btn" :disabled="refreshing" @click="handleRefresh">
          <AppIcon name="refresh" :size="15" />
          {{ refreshing ? '刷新中...' : '刷新节点库' }}
        </button>
      </div>
    </div>

    <!-- Node Catalog Meta Strip -->
    <div v-if="appStore.nodeMeta" class="card card-compact meta-strip">
      <div class="meta-items">
        <span class="meta-item">
          节点总数 <strong class="mono">{{ appStore.nodeMeta.total_nodes }}</strong>
        </span>
        <span class="meta-item">
          覆盖省份 <strong class="mono">{{ appStore.nodeMeta.province_count }}</strong>
        </span>
        <span class="meta-item">
          运营商 <strong class="mono">{{ appStore.nodeMeta.isp_count }}</strong>
        </span>
        <span class="meta-item">
          来源状态
          <span
            class="badge"
            :class="appStore.nodeMeta.source_mode === 'online' ? 'badge-ok' : 'badge-info'"
          >
            {{ sourceModeLabel }}
          </span>
        </span>
        <span class="meta-item">
          上次更新 <strong class="mono">{{ formatDateTime(appStore.nodeMeta.last_updated_at) }}</strong>
        </span>
      </div>
      <div v-if="appStore.nodeMeta.last_error" class="meta-warn">
        上次更新异常：{{ appStore.nodeMeta.last_error }}
      </div>
    </div>

    <!-- Filters & Batch Controls -->
    <div class="card card-compact toolbar">
      <div class="toolbar-row">
        <div class="seg-tabs">
          <button
            type="button"
            class="seg-btn"
            :class="{ active: tabMode === 'all' }"
            @click="tabMode = 'all'"
          >
            全部节点 ({{ appStore.nodes.length }})
          </button>
          <button
            type="button"
            class="seg-btn"
            :class="{ active: tabMode === 'favorites' }"
            @click="tabMode = 'favorites'"
          >
            收藏 ({{ appStore.favorites.size }})
          </button>
        </div>

        <select v-model="selectedProvince" class="select" aria-label="省份筛选">
          <option value="">全部省份</option>
          <option v-for="p in provinces" :key="p" :value="p">{{ p }}</option>
        </select>

        <select v-model="selectedCity" class="select" aria-label="城市筛选">
          <option value="">全部城市</option>
          <option v-for="c in cities" :key="c" :value="c">{{ c }}</option>
        </select>

        <select v-model="selectedIsp" class="select" aria-label="运营商筛选">
          <option value="">全部运营商</option>
          <option v-for="isp in isps" :key="isp" :value="isp">{{ isp }}</option>
        </select>

        <div class="search-wrap">
          <AppIcon name="search" :size="15" class="search-ico" />
          <input
            v-model="keyword"
            type="text"
            class="input search-input"
            placeholder="搜索节点名、城市、IP..."
          />
        </div>

        <select v-model="sortOrder" class="select" aria-label="延迟排序">
          <option value="none">默认排序</option>
          <option value="asc">延迟升序（未测/超时置底）</option>
          <option value="desc">延迟降序（未测/超时置底）</option>
        </select>

        <div class="batch-actions">
          <button
            v-if="!batchRunning"
            type="button"
            class="btn btn-primary"
            :disabled="!filteredNodes.length"
            @click="startBatchProbe"
          >
            <AppIcon name="activity" :size="15" />
            批量测延迟 ({{ filteredNodes.length }})
          </button>
          <button v-else type="button" class="btn btn-danger" @click="stopBatchProbe">
            <AppIcon name="stop" :size="15" />
            停止批量任务
          </button>
        </div>
      </div>

      <!-- Real-Time Batch Progress Strip -->
      <div v-if="appStore.batchTask" class="batch-status">
        <div class="batch-stats mono">
          <span>测试进度 <strong>{{ appStore.batchTask.completed }} / {{ appStore.batchTask.total }}</strong></span>
          <span class="st-ok">可用节点 <strong>{{ appStore.batchTask.available }}</strong></span>
          <span class="st-warn">超时节点 <strong>{{ appStore.batchTask.timeout_count }}</strong></span>
          <span class="st-err">失败节点 <strong>{{ appStore.batchTask.failed_count }}</strong></span>
          <span class="st-rem">剩余节点 <strong>{{ appStore.batchTask.remaining }}</strong></span>
          <span v-if="appStore.batchTask.was_cancelled && !batchRunning" class="badge badge-warn">已手动停止</span>
        </div>
        <div class="progress-track">
          <div class="progress-fill" :style="{ width: `${batchPct}%` }"></div>
        </div>
      </div>
    </div>

    <!-- Virtual Scrolled Node Table -->
    <NodeTable
      :nodes="filteredNodes"
      :favorites="appStore.favorites"
      :latencies="appStore.batchResults"
      :selected-node-id="appStore.selectedNodeId"
      :speed-running="Boolean(appStore.speedTask?.running)"
      @toggle-favorite="handleToggleFavorite"
      @select-node="onSelectNode"
      @test-node="onTestSingleNode"
    />
  </div>
</template>

<style scoped>
.nodes-page {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.header-btns {
  display: flex;
  gap: 8px;
}

.meta-strip {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.meta-items {
  display: flex;
  flex-wrap: wrap;
  gap: 18px;
  font-size: 13px;
  color: var(--text-secondary);
}

.meta-item {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.meta-warn {
  font-size: 12.5px;
  color: var(--accent-warning);
}

.toolbar {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.toolbar-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.seg-tabs {
  display: inline-flex;
  background: var(--bg-surface-muted);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  padding: 2px;
}

.seg-btn {
  border: none;
  background: transparent;
  padding: 5px 11px;
  border-radius: 6px;
  font-size: 12.5px;
  font-weight: 500;
  color: var(--text-muted);
  cursor: pointer;
}

.seg-btn.active {
  background: var(--bg-surface);
  color: var(--text-primary);
  box-shadow: var(--shadow-sm);
}

.search-wrap {
  position: relative;
  flex: 1;
  min-width: 180px;
}

.search-ico {
  position: absolute;
  left: 10px;
  top: 50%;
  transform: translateY(-50%);
  color: var(--text-muted);
  pointer-events: none;
}

.search-input {
  width: 100%;
  padding-left: 32px;
}

.batch-actions {
  margin-left: auto;
}

.batch-status {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding-top: 10px;
  border-top: 1px solid var(--border-subtle);
}

.batch-stats {
  display: flex;
  flex-wrap: wrap;
  gap: 16px;
  font-size: 12.5px;
  color: var(--text-secondary);
}

.st-ok strong {
  color: var(--accent-download);
}

.st-warn strong {
  color: var(--accent-warning);
}

.st-err strong {
  color: var(--accent-danger);
}

.progress-track {
  height: 6px;
  border-radius: 999px;
  background: var(--bg-surface-muted);
  overflow: hidden;
}

.progress-fill {
  height: 100%;
  border-radius: 999px;
  background: linear-gradient(90deg, var(--accent-primary), var(--accent-download));
  transition: width 0.2s ease-out;
}
</style>
