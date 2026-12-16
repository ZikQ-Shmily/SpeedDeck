<script setup lang="ts">
import { onBeforeUnmount, onMounted } from 'vue';
import { api } from './api/client';
import type { ThemeMode } from './api/types';
import AppIcon from './components/AppIcon.vue';
import {
  applyTheme,
  appStore,
  bootstrapApp,
  disconnectRealtime,
  type NavTab,
} from './stores/app';
import AboutView from './views/AboutView.vue';
import HistoryView from './views/HistoryView.vue';
import NodesView from './views/NodesView.vue';
import SettingsView from './views/SettingsView.vue';
import SpeedTestView from './views/SpeedTestView.vue';

const navItems: { id: NavTab; label: string; icon: 'gauge' | 'nodes' | 'history' | 'settings' | 'info' }[] = [
  { id: 'speedtest', label: '网络测速', icon: 'gauge' },
  { id: 'nodes', label: '测速节点', icon: 'nodes' },
  { id: 'history', label: '历史记录', icon: 'history' },
  { id: 'settings', label: '系统设置', icon: 'settings' },
  { id: 'about', label: '关于', icon: 'info' },
];

const themes: { mode: ThemeMode; icon: 'sun' | 'moon' | 'monitor'; title: string }[] = [
  { mode: 'light', icon: 'sun', title: '浅色模式' },
  { mode: 'dark', icon: 'moon', title: '深色模式' },
  { mode: 'system', icon: 'monitor', title: '跟随系统' },
];

function setTheme(mode: ThemeMode) {
  appStore.settings.theme = mode;
  applyTheme(mode);
  api.saveSettings(appStore.settings).catch(() => {});
}

onMounted(() => {
  applyTheme('system');
  bootstrapApp();
});

onBeforeUnmount(() => {
  disconnectRealtime();
});
</script>

<template>
  <div v-if="!appStore.initialized" class="boot-screen">
    <img src="/favicon.svg" alt="SpeedDeck" class="boot-logo" />
    <span>正在初始化 SpeedDeck...</span>
  </div>

  <div v-else class="app-shell">
    <aside class="sidebar">
      <div class="brand-header">
        <img src="/favicon.svg" alt="SpeedDeck" class="brand-icon" />
        <div>
          <div class="brand-title">SpeedDeck</div>
          <div class="brand-sub">测速台 v{{ appStore.systemInfo?.version ?? '1.0.0' }}</div>
        </div>
      </div>

      <nav class="nav-list" aria-label="主导航">
        <button
          v-for="item in navItems"
          :key="item.id"
          type="button"
          class="nav-item"
          :class="{ active: appStore.activeTab === item.id }"
          @click="appStore.activeTab = item.id"
        >
          <AppIcon :name="item.icon" :size="17" />
          <span>{{ item.label }}</span>
          <span v-if="item.id === 'nodes' && appStore.nodes.length" class="nav-badge">
            {{ appStore.nodes.length }}
          </span>
          <span v-if="item.id === 'history' && appStore.history.length" class="nav-badge">
            {{ appStore.history.length }}
          </span>
        </button>
      </nav>

      <div class="sidebar-footer">
        <div class="theme-pills" role="group" aria-label="主题切换">
          <button
            v-for="t in themes"
            :key="t.mode"
            type="button"
            class="theme-pill"
            :class="{ active: appStore.settings.theme === t.mode }"
            :title="t.title"
            @click="setTheme(t.mode)"
          >
            <AppIcon :name="t.icon" :size="15" />
          </button>
        </div>
      </div>
    </aside>

    <main class="main-area">
      <!-- Browser Direct Zero-Relay Banner in Web Mode -->
      <div v-if="appStore.systemInfo?.runtime_mode === 'web'" class="executor-banner">
        <span v-if="appStore.extensionReady">
          <strong>浏览器直连模式</strong>（插件 v{{ appStore.extensionVersion ?? '1.0.0' }}）· 测速流量 100% 由浏览器直连官方节点，<strong>0 流量经过服务器</strong>
          <template v-if="appStore.userGeo?.province || appStore.userGeo?.isp">
            · 识别网络：<code class="mono">{{ [appStore.userGeo.province, appStore.userGeo.city, appStore.userGeo.isp].filter(Boolean).join(' ') }}</code>
          </template>
        </span>
        <span v-else>
          <strong>浏览器直连模式（零服务器流量）</strong> · 请安装 40 KB Chrome / Edge 直连插件，安装后刷新即可由浏览器直连全部官方节点
        </span>
        <span class="badge" :class="appStore.extensionReady ? 'badge-ok' : 'badge-warn'">
          {{ appStore.extensionReady ? '直连插件已连接' : '未检测到插件' }}
        </span>
      </div>

      <div class="main-scroll">
        <SpeedTestView v-show="appStore.activeTab === 'speedtest'" />
        <NodesView v-show="appStore.activeTab === 'nodes'" />
        <HistoryView v-show="appStore.activeTab === 'history'" />
        <SettingsView v-show="appStore.activeTab === 'settings'" />
        <AboutView v-show="appStore.activeTab === 'about'" />
      </div>
    </main>
  </div>

  <!-- Toast Stack -->
  <div class="toast-stack" aria-live="polite">
    <div v-for="toast in appStore.toasts" :key="toast.id" class="toast" :class="toast.kind">
      {{ toast.message }}
    </div>
  </div>
</template>

<style scoped>
.boot-screen {
  min-height: 100vh;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 14px;
  color: var(--text-muted);
}

.boot-logo {
  width: 52px;
  height: 52px;
  border-radius: 14px;
}
</style>
