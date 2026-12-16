<script setup lang="ts">
import { computed } from 'vue';
import type { SpeedSample, SpeedUnit } from '../api/types';
import { convertFromMbps, unitLabel } from '../utils/format';

const props = defineProps<{
  samples: SpeedSample[];
  unit: SpeedUnit;
  height?: number;
}>();

const viewW = 640;
const viewH = computed(() => props.height ?? 190);
const padL = 48;
const padR = 16;
const padT = 18;
const padB = 26;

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
  const plotW = viewW - padL - padR;
  const plotH = viewH.value - padT - padB;
  const maxX = Math.max(1, points.length - 1);

  const coords = points.map((p, idx) => {
    const x = padL + (idx / maxX) * plotW;
    const v = convertFromMbps(p.instant_mbps, props.unit);
    const y = padT + plotH - (Math.min(v, maxVal.value) / maxVal.value) * plotH;
    return [x, y] as const;
  });

  if (coords.length === 1) {
    const [x, y] = coords[0];
    return {
      line: `M ${x} ${y} L ${x + 4} ${y}`,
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
    y: padT + (1 - frac) * (viewH.value - padT - padB),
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

    <svg :viewBox="`0 0 ${viewW} ${viewH}`" class="chart-svg" preserveAspectRatio="none">
      <g v-for="t in yTicks" :key="t.y">
        <line
          :x1="padL"
          :y1="t.y"
          :x2="viewW - padR"
          :y2="t.y"
          stroke="var(--border-subtle)"
          stroke-dasharray="3 3"
        />
        <text :x="padL - 8" :y="t.y + 4" text-anchor="end" class="axis-text mono">
          {{ t.label }}
        </text>
      </g>

      <path v-if="dlPath.area" :d="dlPath.area" fill="rgba(16, 185, 129, 0.14)" />
      <path v-if="dlPath.line" :d="dlPath.line" fill="none" stroke="var(--accent-download)" stroke-width="2.4" stroke-linejoin="round" />

      <path v-if="ulPath.area" :d="ulPath.area" fill="rgba(59, 130, 246, 0.12)" />
      <path v-if="ulPath.line" :d="ulPath.line" fill="none" stroke="var(--accent-upload)" stroke-width="2.4" stroke-linejoin="round" />

      <text
        v-if="!dlPoints.length && !ulPoints.length"
        :x="viewW / 2"
        :y="viewH / 2"
        text-anchor="middle"
        class="empty-text"
      >
        开始测速后将在此实时绘制下载与上传速率曲线
      </text>
    </svg>
  </div>
</template>

<style scoped>
.chart-card {
  width: 100%;
}

.chart-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 10px;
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

.chart-svg {
  width: 100%;
  height: 190px;
  display: block;
}

.axis-text {
  font-size: 10.5px;
  fill: var(--text-muted);
}

.empty-text {
  font-size: 13px;
  fill: var(--text-muted);
}
</style>
