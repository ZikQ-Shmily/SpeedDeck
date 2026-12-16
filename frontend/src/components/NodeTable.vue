<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import type { BatchNodeResult, NodeItem } from '../api/types';
import AppIcon from './AppIcon.vue';

const props = defineProps<{
  nodes: NodeItem[];
  favorites: Set<string>;
  latencies: Record<string, BatchNodeResult>;
  selectedNodeId: string;
  speedRunning: boolean;
}>();

const emit = defineEmits<{
  (e: 'toggleFavorite', nodeId: string): void;
  (e: 'testNode', node: NodeItem): void;
  (e: 'selectNode', node: NodeItem): void;
}>();

const ROW_HEIGHT = 44;
const OVERSCAN = 8;

const scrollerRef = ref<HTMLElement | null>(null);
const scrollTop = ref(0);
const viewportHeight = ref(480);

function onScroll() {
  if (scrollerRef.value) {
    scrollTop.value = scrollerRef.value.scrollTop;
  }
}

function updateHeight() {
  if (scrollerRef.value) {
    viewportHeight.value = scrollerRef.value.clientHeight || 480;
  }
}

let resizeObserver: ResizeObserver | null = null;
onMounted(() => {
  updateHeight();
  if (scrollerRef.value && typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(updateHeight);
    resizeObserver.observe(scrollerRef.value);
  }
});

onBeforeUnmount(() => {
  resizeObserver?.disconnect();
});

const totalHeight = computed(() => props.nodes.length * ROW_HEIGHT);
const startIdx = computed(() => Math.max(0, Math.floor(scrollTop.value / ROW_HEIGHT) - OVERSCAN));
const endIdx = computed(() =>
  Math.min(
    props.nodes.length,
    Math.ceil((scrollTop.value + viewportHeight.value) / ROW_HEIGHT) + OVERSCAN
  )
);
const offsetY = computed(() => startIdx.value * ROW_HEIGHT);
const visibleRows = computed(() => props.nodes.slice(startIdx.value, endIdx.value));

function latencyBadgeClass(res?: BatchNodeResult): string {
  if (!res) return 'lat-idle';
  if (res.status === 'ok' && res.latency_ms !== null) {
    if (res.latency_ms < 40) return 'lat-good';
    if (res.latency_ms < 100) return 'lat-mid';
    return 'lat-high';
  }
  if (res.status === 'timeout') return 'lat-warn';
  if (res.status === 'cancelled') return 'lat-idle';
  return 'lat-err';
}

function latencyLabel(res?: BatchNodeResult): string {
  if (!res) return '未测';
  if (res.status === 'ok' && res.latency_ms !== null) {
    return `${res.latency_ms.toFixed(1)} ms`;
  }
  if (res.status === 'timeout') return '超时';
  if (res.status === 'cancelled') return '已停止';
  return '失败';
}
</script>

<template>
  <div class="vtable-shell">
    <div class="vtable-head">
      <div class="col-fav">收藏</div>
      <div class="col-name">节点名称</div>
      <div class="col-prov">省份</div>
      <div class="col-city">城市</div>
      <div class="col-isp">运营商</div>
      <div class="col-ip">IP</div>
      <div class="col-port">端口</div>
      <div class="col-lat">TCP 延迟</div>
      <div class="col-act">操作</div>
    </div>

    <div ref="scrollerRef" class="vtable-body" @scroll="onScroll">
      <div v-if="!nodes.length" class="vtable-empty">
        当前筛选条件下没有匹配的测速节点
      </div>
      <div v-else class="vtable-spacer" :style="{ height: `${totalHeight}px` }">
        <div class="vtable-window" :style="{ transform: `translateY(${offsetY}px)` }">
          <div
            v-for="node in visibleRows"
            :key="node.id"
            class="vtable-row"
            :class="{ selected: node.id === selectedNodeId }"
            @click="emit('selectNode', node)"
          >
            <div class="col-fav">
              <button
                type="button"
                class="fav-btn"
                :class="{ active: favorites.has(node.id) }"
                :title="favorites.has(node.id) ? '取消收藏' : '收藏节点'"
                @click.stop="emit('toggleFavorite', node.id)"
              >
                <AppIcon :name="favorites.has(node.id) ? 'star-fill' : 'star'" :size="15" />
              </button>
            </div>
            <div class="col-name" :title="node.name">{{ node.name }}</div>
            <div class="col-prov">{{ node.province }}</div>
            <div class="col-city" :title="node.city">{{ node.city }}</div>
            <div class="col-isp">
              <span class="isp-pill">{{ node.isp }}</span>
            </div>
            <div class="col-ip mono">{{ node.ip }}</div>
            <div class="col-port mono">{{ node.port }}</div>
            <div class="col-lat mono">
              <span class="lat-chip" :class="latencyBadgeClass(latencies[node.id])">
                {{ latencyLabel(latencies[node.id]) }}
              </span>
            </div>
            <div class="col-act">
              <button
                type="button"
                class="btn btn-sm btn-primary"
                :disabled="speedRunning"
                @click.stop="emit('testNode', node)"
              >
                测速
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.vtable-shell {
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-md);
  background: var(--bg-surface);
  overflow: hidden;
  display: flex;
  flex-direction: column;
}

.vtable-head,
.vtable-row {
  display: grid;
  grid-template-columns: 38px minmax(96px, 1.3fr) 56px minmax(64px, 0.9fr) 58px 116px 48px 74px 56px;
  align-items: center;
  padding: 0 8px;
  gap: 5px;
}

.vtable-head {
  height: 40px;
  background: var(--bg-surface-muted);
  border-bottom: 1px solid var(--border-subtle);
  font-size: 12px;
  font-weight: 600;
  color: var(--text-muted);
}

.vtable-body {
  height: 480px;
  overflow-y: auto;
  overflow-x: auto;
  position: relative;
}

.vtable-spacer {
  position: relative;
  min-width: 630px;
}

.vtable-window {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
}

.vtable-row {
  height: 44px;
  border-bottom: 1px solid var(--border-subtle);
  font-size: 13px;
  cursor: pointer;
  transition: background 0.12s ease;
}

.vtable-row:hover {
  background: var(--bg-hover);
}

.vtable-row.selected {
  background: var(--bg-active);
}

.vtable-row > div {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.vtable-empty {
  padding: 48px 16px;
  text-align: center;
  color: var(--text-muted);
}

.fav-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
}

.fav-btn:hover {
  background: var(--bg-hover);
}

.fav-btn.active {
  color: var(--accent-warning);
}

.isp-pill {
  display: inline-block;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 11.5px;
  background: var(--bg-surface-muted);
  border: 1px solid var(--border-subtle);
  color: var(--text-secondary);
}

.lat-chip {
  display: inline-block;
  padding: 2px 8px;
  border-radius: 6px;
  font-size: 12px;
  font-weight: 600;
}

.lat-idle {
  color: var(--text-muted);
}

.lat-good {
  color: var(--accent-download);
  background: rgba(16, 185, 129, 0.12);
}

.lat-mid {
  color: var(--accent-warning);
  background: rgba(245, 158, 11, 0.12);
}

.lat-high,
.lat-err {
  color: var(--accent-danger);
  background: rgba(239, 68, 68, 0.12);
}

.lat-warn {
  color: var(--accent-warning);
  background: rgba(245, 158, 11, 0.14);
}
</style>
