<script setup lang="ts">
import { computed } from 'vue';
import type { SpeedPhase, SpeedUnit } from '../api/types';
import { formatSpeedValue, unitLabel } from '../utils/format';

const props = defineProps<{
  mbps: number;
  unit: SpeedUnit;
  phase: SpeedPhase | 'idle';
  progressPct: number;
}>();

// Smooth non-linear scale so both 20 Mbps and 1000+ Mbps look crisp on the dial
const ratio = computed(() => {
  const v = Math.max(0, props.mbps);
  if (v <= 0) return 0;
  // Logarithmic mapping: 0..1000+ Mbps -> 0..1
  return Math.min(1, Math.log10(1 + v / 15) / Math.log10(1 + 1200 / 15));
});

const ARC_LEN = 427.25; // ~240 deg arc at r=102
const dashOffset = computed(() => ARC_LEN * (1 - ratio.value));

const accentColor = computed(() => {
  if (props.phase === 'upload') return 'var(--accent-upload)';
  if (props.phase === 'download' || props.phase === 'completed') return 'var(--accent-download)';
  return 'var(--accent-primary)';
});

const phaseText = computed(() => {
  switch (props.phase) {
    case 'preparing':
      return '准备连接';
    case 'latency':
      return '延迟探测';
    case 'download':
      return '下载测速中';
    case 'upload':
      return '上传测速中';
    case 'completed':
      return '测速完成';
    case 'cancelled':
      return '已停止';
    case 'failed':
      return '测速异常';
    default:
      return '准备就绪';
  }
});

const ticks = [0, 20, 50, 100, 250, 500, 1000];
</script>

<template>
  <div class="gauge-wrap">
    <svg viewBox="0 0 260 206" class="gauge-svg" role="img" aria-label="实时测速仪表盘">
      <defs>
        <linearGradient id="speedGaugeGrad" x1="20" y1="180" x2="240" y2="60" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stop-color="#38BDF8" />
          <stop offset="55%" stop-color="#2563EB" />
          <stop offset="100%" stop-color="#10B981" />
        </linearGradient>
      </defs>

      <!-- Track arc (240 degrees from 150deg to 390deg around 130,130 r=102) -->
      <path
        d="M 41.66 181 A 102 102 0 1 1 218.34 181"
        fill="none"
        stroke="var(--border-subtle)"
        stroke-width="14"
        stroke-linecap="round"
      />

      <!-- Active value arc -->
      <path
        d="M 41.66 181 A 102 102 0 1 1 218.34 181"
        fill="none"
        stroke="url(#speedGaugeGrad)"
        stroke-width="14"
        stroke-linecap="round"
        :stroke-dasharray="ARC_LEN"
        :stroke-dashoffset="dashOffset"
        class="gauge-arc-active"
      />

      <!-- Scale labels -->
      <g class="gauge-ticks">
        <text
          v-for="(t, i) in ticks"
          :key="t"
          :x="130 + 79 * Math.cos(((150 + (i / (ticks.length - 1)) * 240) * Math.PI) / 180)"
          :y="130 + 79 * Math.sin(((150 + (i / (ticks.length - 1)) * 240) * Math.PI) / 180) + 3"
          text-anchor="middle"
        >
          {{ t === 1000 ? '1G' : t }}
        </text>
      </g>

      <!-- Center Readout -->
      <text x="130" y="124" text-anchor="middle" class="gauge-value mono">
        {{ formatSpeedValue(mbps, unit) }}
      </text>
      <text x="130" y="147" text-anchor="middle" class="gauge-unit" :fill="accentColor">
        {{ unitLabel(unit) }}
      </text>
      <text x="130" y="176" text-anchor="middle" class="gauge-phase">
        {{ phaseText }}<template v-if="progressPct > 0 && progressPct < 100"> · {{ Math.round(progressPct) }}%</template>
      </text>
    </svg>
  </div>
</template>

<style scoped>
.gauge-wrap {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 100%;
}

.gauge-svg {
  width: 244px;
  max-width: 100%;
  height: auto;
  overflow: visible;
}

.gauge-arc-active {
  transition: stroke-dashoffset 0.22s ease-out;
}

.gauge-ticks text {
  font-size: 9.5px;
  fill: var(--text-muted);
  font-weight: 500;
}

.gauge-value {
  font-size: 34px;
  font-weight: 700;
  fill: var(--text-primary);
}

.gauge-unit {
  font-size: 13px;
  font-weight: 700;
  letter-spacing: 0.04em;
}

.gauge-phase {
  font-size: 12px;
  fill: var(--text-muted);
  font-weight: 500;
}
</style>
