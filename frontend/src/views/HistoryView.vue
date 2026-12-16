<script setup lang="ts">
import { computed, ref } from 'vue';
import { api } from '../api/client';
import type { SpeedTestResult } from '../api/types';
import AppIcon from '../components/AppIcon.vue';
import SpeedChart from '../components/SpeedChart.vue';
import { appStore, notify } from '../stores/app';
import { renderResultCardPng, triggerFileDownload } from '../utils/exportCard';
import { formatBytes, formatDateTime, formatSpeedWithUnit } from '../utils/format';

const search = ref('');
const dateRange = ref<'all' | '24h' | '7d' | '30d'>('all');
const selectedRecord = ref<SpeedTestResult | null>(null);

const filteredHistory = computed(() => {
  const kw = search.value.trim().toLowerCase();
  const now = Date.now();
  const rangeMs =
    dateRange.value === '24h'
      ? 86400_000
      : dateRange.value === '7d'
        ? 7 * 86400_000
        : dateRange.value === '30d'
          ? 30 * 86400_000
          : 0;

  return appStore.history.filter((item) => {
    if (rangeMs > 0) {
      const ts = new Date(item.created_at).getTime();
      if (!Number.isNaN(ts) && now - ts > rangeMs) return false;
    }
    if (kw) {
      const hay = `${item.node.name} ${item.node.province} ${item.node.city} ${item.node.isp}`.toLowerCase();
      if (!hay.includes(kw)) return false;
    }
    return true;
  });
});

async function handleDelete(id: string) {
  try {
    await api.deleteHistory(id);
    appStore.history = appStore.history.filter((h) => h.id !== id);
    if (selectedRecord.value?.id === id) selectedRecord.value = null;
    notify('已删除测速记录', 'success');
  } catch (e) {
    notify(e instanceof Error ? e.message : '删除失败', 'error');
  }
}

async function handleClearAll() {
  if (!window.confirm('确认清空全部历史测速记录吗？该操作不可撤销。')) return;
  try {
    await api.clearHistory();
    appStore.history = [];
    selectedRecord.value = null;
    notify('已清空全部历史记录', 'success');
  } catch (e) {
    notify(e instanceof Error ? e.message : '清空失败', 'error');
  }
}

async function exportCsv() {
  try {
    const csv = await api.exportHistoryCsv(appStore.settings.hide_ip_in_export);
    const blob = new Blob(['\uFEFF' + csv], { type: 'text/csv;charset=utf-8' });
    triggerFileDownload(blob, `SpeedDeck_History_${new Date().toISOString().slice(0, 10)}.csv`);
    notify('已导出 CSV 文件', 'success');
  } catch (e) {
    notify(e instanceof Error ? e.message : '导出 CSV 失败', 'error');
  }
}

function exportJson() {
  const sanitized = filteredHistory.value.map((r) => ({
    ...r,
    node: appStore.settings.hide_ip_in_export ? { ...r.node, ip: '[hidden]' } : r.node,
  }));
  const blob = new Blob([JSON.stringify(sanitized, null, 2)], {
    type: 'application/json;charset=utf-8',
  });
  triggerFileDownload(blob, `SpeedDeck_History_${new Date().toISOString().slice(0, 10)}.json`);
  notify('已导出 JSON 文件', 'success');
}

function exportPng(item: SpeedTestResult) {
  try {
    const dataUrl = renderResultCardPng(
      item,
      appStore.settings.speed_unit,
      appStore.settings.hide_ip_in_export
    );
    const stamp = item.created_at.replace(/[:.]/g, '-').slice(0, 19);
    triggerFileDownload(dataUrl, `SpeedDeck_${item.node.name}_${stamp}.png`);
    notify('已生成并导出 PNG 测速图', 'success');
  } catch (e) {
    notify(e instanceof Error ? e.message : '图片导出失败', 'error');
  }
}
</script>

<template>
  <div class="history-page">
    <div class="page-header">
      <div>
        <h1 class="page-title">历史记录</h1>
        <p class="page-subtitle">SQLite 本地持久化存储 · 支持时间/节点筛选与 CSV、JSON、品牌 PNG 导出</p>
      </div>
      <div class="header-btns">
        <button type="button" class="btn" :disabled="!filteredHistory.length" @click="exportCsv">
          <AppIcon name="file-csv" :size="15" />
          导出 CSV
        </button>
        <button type="button" class="btn" :disabled="!filteredHistory.length" @click="exportJson">
          <AppIcon name="file-json" :size="15" />
          导出 JSON
        </button>
        <button
          type="button"
          class="btn btn-danger"
          :disabled="!appStore.history.length"
          @click="handleClearAll"
        >
          <AppIcon name="trash" :size="15" />
          清空记录
        </button>
      </div>
    </div>

    <div class="card card-compact filter-row">
      <div class="search-wrap">
        <AppIcon name="search" :size="15" class="search-ico" />
        <input v-model="search" type="text" class="input search-input" placeholder="按节点名称、省份、城市或运营商筛选..." />
      </div>
      <select v-model="dateRange" class="select">
        <option value="all">全部时间</option>
        <option value="24h">近 24 小时</option>
        <option value="7d">近 7 天</option>
        <option value="30d">近 30 天</option>
      </select>
      <span class="count-label">共 {{ filteredHistory.length }} 条记录</span>
    </div>

    <div class="history-layout">
      <div class="card list-card">
        <div v-if="!filteredHistory.length" class="empty-box">
          暂无匹配的测速历史记录
        </div>
        <table v-else class="hist-table">
          <thead>
            <tr>
              <th>时间</th>
              <th>节点</th>
              <th>下载</th>
              <th>上传</th>
              <th>TCP 延迟 / 抖动</th>
              <th>流量</th>
              <th>操作</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="item in filteredHistory"
              :key="item.id"
              :class="{ active: selectedRecord?.id === item.id }"
              @click="selectedRecord = item"
            >
              <td class="mono">{{ formatDateTime(item.created_at) }}</td>
              <td>
                <div class="node-cell">
                  <strong>{{ item.node.name }}</strong>
                  <span>{{ item.node.province }} · {{ item.node.isp }}</span>
                </div>
              </td>
              <td class="mono val-dl">{{ formatSpeedWithUnit(item.download_avg_mbps, appStore.settings.speed_unit) }}</td>
              <td class="mono val-ul">{{ formatSpeedWithUnit(item.upload_avg_mbps, appStore.settings.speed_unit) }}</td>
              <td class="mono">
                {{ item.latency.avg_ms != null ? `${item.latency.avg_ms.toFixed(1)} ms` : '-' }}
                <span class="sub-dim"> / {{ item.latency.jitter_ms != null ? `${item.latency.jitter_ms.toFixed(1)} ms` : '-' }}</span>
              </td>
              <td class="mono">{{ formatBytes(item.total_bytes) }}</td>
              <td class="row-actions" @click.stop>
                <button type="button" class="btn btn-sm" title="导出 PNG" @click="exportPng(item)">
                  <AppIcon name="image" :size="14" />
                </button>
                <button type="button" class="btn btn-sm" title="删除" @click="handleDelete(item.id)">
                  <AppIcon name="trash" :size="14" />
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <!-- Detail Drawer Card -->
      <div v-if="selectedRecord" class="card detail-card">
        <div class="detail-head">
          <div>
            <h3>{{ selectedRecord.node.name }}</h3>
            <p>{{ selectedRecord.node.province }} · {{ selectedRecord.node.city }} · {{ selectedRecord.node.isp }}</p>
          </div>
          <button type="button" class="btn btn-primary btn-sm" @click="exportPng(selectedRecord)">
            <AppIcon name="image" :size="14" />
            导出 PNG
          </button>
        </div>

        <div class="detail-grid mono">
          <div><span>下载平均</span><strong>{{ formatSpeedWithUnit(selectedRecord.download_avg_mbps, appStore.settings.speed_unit) }}</strong></div>
          <div><span>下载峰值</span><strong>{{ formatSpeedWithUnit(selectedRecord.download_peak_mbps, appStore.settings.speed_unit) }}</strong></div>
          <div><span>上传平均</span><strong>{{ formatSpeedWithUnit(selectedRecord.upload_avg_mbps, appStore.settings.speed_unit) }}</strong></div>
          <div><span>上传峰值</span><strong>{{ formatSpeedWithUnit(selectedRecord.upload_peak_mbps, appStore.settings.speed_unit) }}</strong></div>
          <div><span>TCP 延迟</span><strong>{{ selectedRecord.latency.avg_ms?.toFixed(2) ?? '-' }} ms</strong></div>
          <div><span>TCP 失败率</span><strong>{{ selectedRecord.latency.tcp_fail_rate_pct.toFixed(1) }}%</strong></div>
          <div><span>执行端</span><strong>{{ selectedRecord.executor_label }}</strong></div>
          <div><span>总耗时 / 流量</span><strong>{{ selectedRecord.duration_secs.toFixed(1) }}s / {{ formatBytes(selectedRecord.total_bytes) }}</strong></div>
        </div>

        <SpeedChart :samples="selectedRecord.samples" :unit="appStore.settings.speed_unit" :height="170" />
      </div>
    </div>
  </div>
</template>

<style scoped>
.history-page {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.header-btns {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}

.filter-row {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.search-wrap {
  position: relative;
  flex: 1;
  min-width: 200px;
}

.search-ico {
  position: absolute;
  left: 10px;
  top: 50%;
  transform: translateY(-50%);
  color: var(--text-muted);
}

.search-input {
  width: 100%;
  padding-left: 32px;
}

.count-label {
  font-size: 12.5px;
  color: var(--text-muted);
}

.history-layout {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.list-card {
  padding: 0;
  overflow-x: auto;
}

.empty-box {
  padding: 48px;
  text-align: center;
  color: var(--text-muted);
}

.hist-table {
  width: 100%;
  border-collapse: collapse;
  min-width: 760px;
}

.hist-table th,
.hist-table td {
  padding: 11px 14px;
  border-bottom: 1px solid var(--border-subtle);
  text-align: left;
  font-size: 13px;
}

.hist-table th {
  background: var(--bg-surface-muted);
  font-size: 12px;
  color: var(--text-muted);
  font-weight: 600;
}

.hist-table tbody tr {
  cursor: pointer;
}

.hist-table tbody tr:hover {
  background: var(--bg-hover);
}

.hist-table tbody tr.active {
  background: var(--bg-active);
}

.node-cell {
  display: flex;
  flex-direction: column;
}

.node-cell span {
  font-size: 11.5px;
  color: var(--text-muted);
}

.val-dl {
  color: var(--accent-download);
  font-weight: 600;
}

.val-ul {
  color: var(--accent-upload);
  font-weight: 600;
}

.sub-dim {
  color: var(--text-muted);
  font-size: 12px;
}

.row-actions {
  display: flex;
  gap: 6px;
}

.detail-card {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.detail-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.detail-head h3 {
  margin: 0;
  font-size: 16px;
}

.detail-head p {
  margin: 2px 0 0;
  font-size: 12.5px;
  color: var(--text-muted);
}

.detail-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
  gap: 10px;
}

.detail-grid > div {
  background: var(--bg-surface-muted);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  padding: 10px 12px;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.detail-grid span {
  font-size: 11.5px;
  color: var(--text-muted);
}
</style>
