import type { SpeedTestResult, SpeedUnit } from '../api/types';
import { formatBytes, formatDateTime, formatSpeedValue, unitLabel } from './format';

/**
 * Render a clean, high-DPI SpeedDeck branded PNG speedtest report card on an offscreen Canvas.
 * Protects user privacy by omitting client public IP and optionally masking node endpoint IP.
 */
export function renderResultCardPng(
  result: SpeedTestResult,
  unit: SpeedUnit,
  hideIp = true
): string {
  const width = 1200;
  const height = 680;
  const dpr = 2;

  const canvas = document.createElement('canvas');
  canvas.width = width * dpr;
  canvas.height = height * dpr;
  const ctx = canvas.getContext('2d');
  if (!ctx) {
    throw new Error('无法初始化 Canvas 渲染上下文');
  }
  ctx.scale(dpr, dpr);

  // Dark executive slate background
  const bgGrad = ctx.createLinearGradient(0, 0, width, height);
  bgGrad.addColorStop(0, '#0B1222');
  bgGrad.addColorStop(0.55, '#101B34');
  bgGrad.addColorStop(1, '#09101E');
  ctx.fillStyle = bgGrad;
  ctx.fillRect(0, 0, width, height);

  // Subtle glow accents
  const glow1 = ctx.createRadialGradient(180, 120, 10, 180, 120, 380);
  glow1.addColorStop(0, 'rgba(56, 189, 248, 0.14)');
  glow1.addColorStop(1, 'rgba(56, 189, 248, 0)');
  ctx.fillStyle = glow1;
  ctx.fillRect(0, 0, width, height);

  const glow2 = ctx.createRadialGradient(1040, 560, 10, 1040, 560, 420);
  glow2.addColorStop(0, 'rgba(16, 185, 129, 0.12)');
  glow2.addColorStop(1, 'rgba(16, 185, 129, 0)');
  ctx.fillStyle = glow2;
  ctx.fillRect(0, 0, width, height);

  // Outer subtle frame
  roundRect(ctx, 28, 28, width - 56, height - 56, 22);
  ctx.strokeStyle = 'rgba(148, 163, 184, 0.18)';
  ctx.lineWidth = 1.5;
  ctx.stroke();

  // Brand emblem (vector gauge)
  const bx = 68;
  const by = 64;
  roundRect(ctx, bx, by, 54, 54, 14);
  ctx.fillStyle = '#0F172A';
  ctx.fill();
  ctx.strokeStyle = 'rgba(56, 189, 248, 0.45)';
  ctx.lineWidth = 2;
  ctx.stroke();

  ctx.beginPath();
  ctx.arc(bx + 27, by + 30, 16, Math.PI * 0.8, Math.PI * 2.2);
  const arcGrad = ctx.createLinearGradient(bx + 10, by + 30, bx + 44, by + 16);
  arcGrad.addColorStop(0, '#38BDF8');
  arcGrad.addColorStop(1, '#10B981');
  ctx.strokeStyle = arcGrad;
  ctx.lineWidth = 4.5;
  ctx.lineCap = 'round';
  ctx.stroke();

  ctx.beginPath();
  ctx.moveTo(bx + 27, by + 30);
  ctx.lineTo(bx + 39, by + 19);
  ctx.strokeStyle = '#34D399';
  ctx.lineWidth = 3;
  ctx.stroke();

  // Brand title
  ctx.fillStyle = '#F8FAFC';
  ctx.font = '700 30px -apple-system, BlinkMacSystemFont, "Segoe UI", Inter, sans-serif';
  ctx.fillText('SpeedDeck', bx + 70, by + 28);
  ctx.fillStyle = '#94A3B8';
  ctx.font = '500 14px -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif';
  ctx.fillText('测速台 · 开源跨平台网络测速报告', bx + 70, by + 50);

  // Node pill on top right
  const nodeTitle = `${result.node.name}  ·  ${result.node.province} ${result.node.city}  ·  ${result.node.isp}`;
  ctx.font = '600 15px -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif';
  const pillW = Math.min(540, ctx.measureText(nodeTitle).width + 44);
  const pillX = width - 68 - pillW;
  roundRect(ctx, pillX, 70, pillW, 40, 20);
  ctx.fillStyle = 'rgba(30, 41, 59, 0.85)';
  ctx.fill();
  ctx.strokeStyle = 'rgba(56, 189, 248, 0.35)';
  ctx.lineWidth = 1;
  ctx.stroke();
  ctx.fillStyle = '#E2E8F0';
  ctx.fillText(nodeTitle, pillX + 22, 95);

  // 4 Primary KPI Cards
  const cardsY = 152;
  const cardH = 164;
  const gap = 20;
  const cardW = (width - 136 - gap * 3) / 4;
  const uLabel = unitLabel(unit);

  const metrics = [
    {
      label: '下载平均速率',
      value: formatSpeedValue(result.download_avg_mbps, unit),
      unit: uLabel,
      sub: `峰值 ${formatSpeedValue(result.download_peak_mbps, unit)} ${uLabel}`,
      accent: '#34D399',
    },
    {
      label: '上传平均速率',
      value: formatSpeedValue(result.upload_avg_mbps, unit),
      unit: uLabel,
      sub: `峰值 ${formatSpeedValue(result.upload_peak_mbps, unit)} ${uLabel}`,
      accent: '#60A5FA',
    },
    {
      label: 'TCP 平均延迟',
      value: result.latency.avg_ms !== null ? result.latency.avg_ms.toFixed(1) : '-',
      unit: 'ms',
      sub:
        result.latency.min_ms !== null && result.latency.max_ms !== null
          ? `最小 ${result.latency.min_ms.toFixed(1)} / 最大 ${result.latency.max_ms.toFixed(1)} ms`
          : '无可用采样',
      accent: '#38BDF8',
    },
    {
      label: '网络抖动',
      value: result.latency.jitter_ms !== null ? result.latency.jitter_ms.toFixed(1) : '-',
      unit: 'ms',
      sub: `TCP 失败率 ${result.latency.tcp_fail_rate_pct.toFixed(1)}% (${result.latency.failed}/${result.latency.sent})`,
      accent: '#FBBF24',
    },
  ];

  metrics.forEach((m, idx) => {
    const cx = 68 + idx * (cardW + gap);
    roundRect(ctx, cx, cardsY, cardW, cardH, 16);
    ctx.fillStyle = 'rgba(15, 23, 42, 0.72)';
    ctx.fill();
    ctx.strokeStyle = 'rgba(148, 163, 184, 0.16)';
    ctx.lineWidth = 1;
    ctx.stroke();

    // Accent bar
    roundRect(ctx, cx + 18, cardsY + 18, 4, 20, 2);
    ctx.fillStyle = m.accent;
    ctx.fill();

    ctx.fillStyle = '#94A3B8';
    ctx.font = '500 14px -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif';
    ctx.fillText(m.label, cx + 32, cardsY + 34);

    ctx.fillStyle = '#F8FAFC';
    ctx.font = '700 38px ui-monospace, SFMono-Regular, Menlo, monospace';
    ctx.fillText(m.value, cx + 20, cardsY + 96);

    const valWidth = ctx.measureText(m.value).width;
    ctx.fillStyle = m.accent;
    ctx.font = '600 16px -apple-system, BlinkMacSystemFont, Inter, sans-serif';
    ctx.fillText(m.unit, cx + 26 + valWidth, cardsY + 95);

    ctx.fillStyle = '#94A3B8';
    ctx.font = '400 13px -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif';
    ctx.fillText(m.sub, cx + 20, cardsY + 136);
  });

  // Mini Speed Curve Panel
  const chartX = 68;
  const chartY = 344;
  const chartW = width - 136;
  const chartH = 212;

  roundRect(ctx, chartX, chartY, chartW, chartH, 16);
  ctx.fillStyle = 'rgba(15, 23, 42, 0.65)';
  ctx.fill();
  ctx.strokeStyle = 'rgba(148, 163, 184, 0.15)';
  ctx.stroke();

  ctx.fillStyle = '#CBD5E1';
  ctx.font = '600 14px -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif';
  ctx.fillText('实时速率轨迹曲线', chartX + 22, chartY + 30);

  // Legend
  ctx.fillStyle = '#34D399';
  ctx.fillRect(chartX + chartW - 210, chartY + 20, 12, 4);
  ctx.fillStyle = '#CBD5E1';
  ctx.font = '500 12px -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif';
  ctx.fillText('下载速率', chartX + chartW - 190, chartY + 27);

  ctx.fillStyle = '#60A5FA';
  ctx.fillRect(chartX + chartW - 110, chartY + 20, 12, 4);
  ctx.fillStyle = '#CBD5E1';
  ctx.fillText('上传速率', chartX + chartW - 90, chartY + 27);

  const dlAll = result.samples.filter((s) => s.phase === 'download');
  const dlSteady = dlAll.filter((s) => !s.is_warmup);
  const dlSamples = dlSteady.length >= 2 ? dlSteady : dlAll;

  const ulAll = result.samples.filter((s) => s.phase === 'upload');
  const ulSteady = ulAll.filter((s) => !s.is_warmup);
  const ulSamples = ulSteady.length >= 2 ? ulSteady : ulAll;
  const maxRate = Math.max(
    10,
    ...dlSamples.map((s) => s.instant_mbps),
    ...ulSamples.map((s) => s.instant_mbps),
    result.download_peak_mbps,
    result.upload_peak_mbps
  );

  const plotX = chartX + 26;
  const plotY = chartY + 48;
  const plotW = chartW - 52;
  const plotH = chartH - 72;

  // Horizontal grid lines
  for (let i = 0; i <= 3; i++) {
    const gy = plotY + (plotH * i) / 3;
    ctx.beginPath();
    ctx.moveTo(plotX, gy);
    ctx.lineTo(plotX + plotW, gy);
    ctx.strokeStyle = 'rgba(148, 163, 184, 0.12)';
    ctx.lineWidth = 1;
    ctx.stroke();
  }

  drawSeries(ctx, dlSamples.map((s) => s.instant_mbps), maxRate, plotX, plotY, plotW, plotH, '#34D399', 'rgba(52, 211, 153, 0.16)');
  drawSeries(ctx, ulSamples.map((s) => s.instant_mbps), maxRate, plotX, plotY, plotW, plotH, '#60A5FA', 'rgba(96, 165, 250, 0.14)');

  // Footer metadata (privacy-safe: client public IP never included; node IP masked if hideIp=true)
  const footerY = 594;
  ctx.fillStyle = '#94A3B8';
  ctx.font = '500 13px -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif';
  const nodeEndpoint = hideIp ? '已隐藏节点 IP（隐私保护）' : `${result.node.ip}:${result.node.port}`;
  ctx.fillText(
    `测试时间: ${formatDateTime(result.created_at)}   ·   耗时: ${result.duration_secs.toFixed(1)}s   ·   消耗流量: ${formatBytes(result.total_bytes)}`,
    68,
    footerY
  );
  ctx.fillStyle = '#64748B';
  ctx.fillText(
    `执行端: ${result.executor_label}   ·   节点地址: ${nodeEndpoint}   ·   github.com/ZikQ-Shmily/SpeedDeck`,
    68,
    footerY + 26
  );

  return canvas.toDataURL('image/png');
}

function drawSeries(
  ctx: CanvasRenderingContext2D,
  values: number[],
  maxVal: number,
  x: number,
  y: number,
  w: number,
  h: number,
  stroke: string,
  fill: string
): void {
  if (values.length < 2) return;
  ctx.beginPath();
  values.forEach((v, idx) => {
    const px = x + (idx / (values.length - 1)) * w;
    const py = y + h - (Math.min(v, maxVal) / maxVal) * h;
    if (idx === 0) ctx.moveTo(px, py);
    else ctx.lineTo(px, py);
  });
  ctx.strokeStyle = stroke;
  ctx.lineWidth = 2.5;
  ctx.lineJoin = 'round';
  ctx.stroke();

  ctx.lineTo(x + w, y + h);
  ctx.lineTo(x, y + h);
  ctx.closePath();
  ctx.fillStyle = fill;
  ctx.fill();
}

function roundRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number
): void {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.lineTo(x + w - r, y);
  ctx.quadraticCurveTo(x + w, y, x + w, y + r);
  ctx.lineTo(x + w, y + h - r);
  ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
  ctx.lineTo(x + r, y + h);
  ctx.quadraticCurveTo(x, y + h, x, y + h - r);
  ctx.lineTo(x, y + r);
  ctx.quadraticCurveTo(x, y, x + r, y);
  ctx.closePath();
}

export function triggerFileDownload(dataUrlOrBlob: string | Blob, filename: string): void {
  const link = document.createElement('a');
  if (typeof dataUrlOrBlob === 'string') {
    link.href = dataUrlOrBlob;
  } else {
    link.href = URL.createObjectURL(dataUrlOrBlob);
  }
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  document.body.removeChild(link);
  if (typeof dataUrlOrBlob !== 'string') {
    window.setTimeout(() => URL.revokeObjectURL(link.href), 5000);
  }
}
