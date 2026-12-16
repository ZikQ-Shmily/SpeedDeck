<script setup lang="ts">
import { ref } from 'vue';
import { api } from '../api/client';
import AppIcon from '../components/AppIcon.vue';
import { applyTheme, appStore, notify } from '../stores/app';
import { SPEED_UNITS } from '../utils/format';

const saving = ref(false);

async function saveSettings() {
  saving.value = true;
  try {
    const saved = await api.saveSettings(appStore.settings);
    appStore.settings = saved;
    applyTheme(saved.theme);
    notify('系统设置已保存', 'success');
  } catch (e) {
    notify(e instanceof Error ? e.message : '保存设置失败', 'error');
  } finally {
    saving.value = false;
  }
}

async function clearCache() {
  try {
    const payload = await api.clearNodeCache();
    appStore.nodes = payload.nodes;
    appStore.nodeMeta = payload.meta;
    notify('已清除本地节点缓存并恢复内置快照', 'success');
  } catch (e) {
    notify(e instanceof Error ? e.message : '清理缓存失败', 'error');
  }
}

async function clearHistory() {
  if (!window.confirm('确认清空所有历史测速记录吗？')) return;
  try {
    await api.clearHistory();
    appStore.history = [];
    notify('已清空历史记录', 'success');
  } catch (e) {
    notify(e instanceof Error ? e.message : '清空失败', 'error');
  }
}
</script>

<template>
  <div class="settings-page">
    <div class="page-header">
      <div>
        <h1 class="page-title">系统设置</h1>
        <p class="page-subtitle">配置外观主题、测速参数、节点同步策略与本地缓存</p>
      </div>
      <button type="button" class="btn btn-primary" :disabled="saving" @click="saveSettings">
        <AppIcon name="check" :size="15" />
        {{ saving ? '保存中...' : '保存设置' }}
      </button>
    </div>

    <div class="settings-grid">
      <!-- Appearance & Units -->
      <div class="card section-card">
        <h3>外观与显示</h3>
        <div class="field-row">
          <label>界面主题</label>
          <select v-model="appStore.settings.theme" class="select" @change="applyTheme(appStore.settings.theme)">
            <option value="system">跟随系统外观</option>
            <option value="light">浅色模式</option>
            <option value="dark">深色模式</option>
          </select>
        </div>
        <div class="field-row">
          <label>默认速率单位</label>
          <select v-model="appStore.settings.speed_unit" class="select">
            <option v-for="u in SPEED_UNITS" :key="u.value" :value="u.value">{{ u.label }}</option>
          </select>
        </div>
        <div class="field-row">
          <label>导出图片/文件隐藏敏感 IP</label>
          <input v-model="appStore.settings.hide_ip_in_export" type="checkbox" />
        </div>
      </div>

      <!-- Speedtest Parameters -->
      <div class="card section-card">
        <h3>测速参数</h3>
        <div class="field-row">
          <label>默认测速模式</label>
          <select v-model="appStore.settings.test_config.mode" class="select">
            <option value="full">完整双向测速（下载 + 上传）</option>
            <option value="download_only">仅下载测速</option>
            <option value="upload_only">仅上传测速</option>
          </select>
        </div>
        <div class="field-row">
          <label>下载线程数 (1-32)</label>
          <input v-model.number="appStore.settings.test_config.download_threads" type="number" min="1" max="32" class="input num-in" />
        </div>
        <div class="field-row">
          <label>上传线程数 (1-32)</label>
          <input v-model.number="appStore.settings.test_config.upload_threads" type="number" min="1" max="32" class="input num-in" />
        </div>
        <div class="field-row">
          <label>测速持续时间（秒，1-60）</label>
          <input v-model.number="appStore.settings.test_config.duration_secs" type="number" min="1" max="60" class="input num-in" />
        </div>
        <div class="field-row">
          <label>预热时间（秒，0-15）</label>
          <input v-model.number="appStore.settings.test_config.warmup_secs" type="number" min="0" max="15" class="input num-in" />
        </div>
        <div class="field-row">
          <label>连接超时（秒，1-30）</label>
          <input v-model.number="appStore.settings.test_config.connect_timeout_secs" type="number" min="1" max="30" class="input num-in" />
        </div>
        <div class="field-row">
          <label>单节点延迟探测次数 (1-20)</label>
          <input v-model.number="appStore.settings.test_config.latency_count" type="number" min="1" max="20" class="input num-in" />
        </div>
        <div class="field-row">
          <label>批量延迟探测并发数 (1-128)</label>
          <input v-model.number="appStore.settings.test_config.batch_concurrency" type="number" min="1" max="128" class="input num-in" />
        </div>
      </div>

      <!-- Node Sync & Storage -->
      <div class="card section-card">
        <h3>节点库与缓存管理</h3>
        <div class="field-row">
          <label>启动时后台自动检查节点更新</label>
          <input v-model="appStore.settings.auto_refresh_nodes" type="checkbox" />
        </div>
        <div class="field-row">
          <label>节点检查周期（小时，默认 6）</label>
          <input v-model.number="appStore.settings.node_refresh_interval_hours" type="number" min="1" max="168" class="input num-in" />
        </div>
        <div class="action-row">
          <button type="button" class="btn" @click="clearCache">重置节点缓存为内置快照</button>
          <button type="button" class="btn btn-danger" @click="clearHistory">清空全部历史记录</button>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.settings-page {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.settings-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(360px, 1fr));
  gap: 16px;
}

.section-card {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.section-card h3 {
  margin: 0 0 4px;
  font-size: 15.5px;
}

.field-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
}

.field-row label {
  font-size: 13.5px;
  color: var(--text-secondary);
}

.num-in {
  width: 110px;
}

.action-row {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  padding-top: 6px;
}

.hint {
  margin: 0;
  font-size: 12.5px;
  color: var(--text-muted);
}
</style>
