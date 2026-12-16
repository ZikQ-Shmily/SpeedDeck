<script setup lang="ts">
import { computed } from 'vue';
import type { SpeedSample, SpeedUnit } from '../api/types';
import { convertFromMbps, unitLabel } from '../utils/format';

const props = defineProps<{
  samples: SpeedSample[];
  unit: SpeedUnit;
  height?: number;
}>();

const viewW = 600;
const viewH = 160;
const padT = 8;
const padB = 8;

const dlPoints = computed(() => {
  const all = props.samples.filter((s) => s.phase === 'download');
  const steady = all.filter((s) => !s.is_warmup);
  return steady.length >= 2 ? steady : all;
});
const ulPoints = computed(() => {
  const all = props.samples.filter((s) => s.phase === 'upload');
  const steady = all.filter((s) => !s.is_warmup);
  return steady.length >= 2 ? steady : all;
});

const maxVal = computed(() => {
  const vals = [
    ...dlPoints.value.map((s) => convertFromMbps(s.instant_mbps, props.unit)),
    ...ulPoints.value.map((s) => convertFromMbps(s.instant_mbps, props.unit)),
  ];
  const rawMax = Math.max(0, ...vals);
  if (rawMax <= 0) {
    return props.unit === 'gbps' ? 1 : props.unit === 'gbps_bytes' ? 0.1 : 100;
  }
  return rawMax * 1.15;
});

function buildPaths(points: SpeedSample[]) {
  if (points.length === 0) return { line: '', area: '' };
  const plotW = viewW;
  const plotH = viewH - padT - padB;
  const maxX = Math.max(1, points.length - 1);

  const coords = points.map((p, idx) => {
    const x = (idx / maxX) * plotW;
    const v = convertFromMbps(p.instant_mbps, props.unit);
    const y = padT + plotH - (Math.min(v, maxVal.value) / maxVal.value) * plotH;
    return [x, y] as const;
  });

  if (coords.length === 1) {
    const [x, y] = coords[0];
    return {
      line: `M ${x} ${y} L ${Math.min(plotW, x + 6)} ${y}`,
      area: '',
    };
  }

  const line = coords
    .map(([x, y], idx) => `${idx === 0 ? 'M' : 'L'} ${x.toFixed(1)} ${y.toFixed(1)}`)
    .join(' ');
  const lastX = coords[coords.length - 1][0].toFixed(1);
  const firstX = coords[0][0].toFixed(1);
  const bottomY = (padT + plotH).toFixed(1);
  const area = `${line} L ${lastX} ${bottomY} L ${firstX} ${bottomY} Z`;
  return { line, area };
}

const dlPath = computed(() => buildPaths(dlPoints.value));
const ulPath = computed(() => buildPaths(ulPoints.value));

const yTicks = computed(() => {
  const m = maxVal.value;
  return [1, 0.66, 0.33, 0].map((frac) => ({
    y: padT + (1 - frac) * (viewH - padT - padB),
    topPct: ((padT + (1 - frac) * (viewH - padT - padB)) / viewH) * 100,
    label: m * frac >= 100 ? (m * frac).toFixed(0) : (m * frac).toFixed(1),
  }));
});
</script>

<template>
  <div class="chart-card">
    <div class="chart-header">
      <span class="chart-title">实时速度曲线 ({{ unitLabel(unit) }})</span>
      <div class="chart-legend">
        <span class="legend-item"><i class="dot dl"></i>下载</span>
        <span class="legend-item"><i class="dot ul"></i>上传</span>
      </div>
    </div>

    <div class="chart-body" :style="height ? { minHeight: `${height}px` } : undefined">
      <!-- Native HTML Y-axis labels so text never stretches or squishes -->
      <div class="chart-y-axis" aria-hidden="true">
        <span
          v-for="t in yTicks"
          :key="t.y"
          class="y-tick-label mono"
          :style="{ top: `${t.topPct}%` }"
        >
          {{ t.label }}
        </span>
      </div>

      <!-- SVG plot area only draws lines & areas (with non-scaling-stroke for crisp uniform width) -->
      <div class="chart-plot">
        <svg :viewBox="`0 0 ${viewW} ${viewH}`" class="chart-svg" preserveAspectRatio="none">
          <line
            v-for="t in yTicks"
            :key="t.y"
            x1="0"
            :y1="t.y"
            :x2="viewW"
            :y2="t.y"
            stroke="var(--border-subtle)"
            stroke-dasharray="4 4"
            vector-effect="non-scaling-stroke"
          />

          <path v-if="dlPath.area" :d="dlPath.area" fill="rgba(16, 185, 129, 0.14)" />
          <path
            v-if="dlPath.line"
            :d="dlPath.line"
            fill="none"
            stroke="var(--accent-download)"
            stroke-width="2.2"
            stroke-linejoin="round"
            vector-effect="non-scaling-stroke"
          />

          <path v-if="ulPath.area" :d="ulPath.area" fill="rgba(59, 130, 246, 0.12)" />
          <path
            v-if="ulPath.line"
            :d="ulPath.line"
            fill="none"
            stroke="var(--accent-upload)"
            stroke-width="2.2"
            stroke-linejoin="round"
            vector-effect="non-scaling-stroke"
          />
        </svg>

        <div v-if="!dlPoints.length && !ulPoints.length" class="chart-empty">
          开始测速后将在此实时绘制下载与上传速率曲线
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.chart-card {
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
}

.chart-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 10px;
  flex-shrink: 0;
}

.chart-title {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--text-secondary);
}

.chart-legend {
  display: flex;
  gap: 14px;
  font-size: 12px;
  color: var(--text-muted);
}

.legend-item {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.dot {
  display: inline-block;
  width: 10px;
  height: 3.5px;
  border-radius: 2px;
}

.dot.dl {
  background: var(--accent-download);
}

.dot.ul {
  background: var(--accent-upload);
}

.chart-body {
  flex: 1;
  min-height: 132px;
  display: flex;
  align-items: stretch;
  gap: 10px;
}

.chart-y-axis {
  position: relative;
  width: 42px;
  flex-shrink: 0;
}

.y-tick-label {
  position: absolute;
  right: 0;
  transform: translateY(-50%);
  font-size: 11px;
  line-height: 1;
  color: var(--text-muted);
  white-space: nowrap;
}

.chart-plot {
  position: relative;
  flex: 1;
  min-width: 0;
}

.chart-svg {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  display: block;
}

.chart-empty {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  text-align: center;
  padding: 0 12px;
  font-size: 13px;
  color: var(--text-muted);
  pointer-events: none;
}
</style>
