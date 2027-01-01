import { useId } from "react";
import { cn } from "../lib/utils";
import { fmtBytes } from "../lib/format";
import type { SpeedSample } from "../lib/types";

/** Storage ring drawn from real byte counts. Without a known quota the scale is the next round size. */
export function StorageRing({
  used,
  limit,
  size = 132,
  stroke = 11,
  label,
  className,
}: {
  used: number;
  /** Quota when the provider reports one, otherwise null. */
  limit?: number | null;
  size?: number;
  stroke?: number;
  label?: string;
  className?: string;
}) {
  const id = useId();
  const scale = limit && limit > 0 ? limit : niceScale(used);
  const frac = scale > 0 ? Math.max(0, Math.min(1, used / scale)) : 0;
  const r = (size - stroke) / 2;
  const c = 2 * Math.PI * r;
  const cx = size / 2;

  return (
    <div className={cn("flex items-center gap-5", className)}>
      <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} role="img" aria-label={`${fmtBytes(used)} used of ${fmtBytes(scale)} scale`}>
        <defs>
          <linearGradient id={id} x1="0" y1="0" x2="1" y2="1">
            <stop offset="0%" stopColor="#7c3aed" />
            <stop offset="100%" stopColor="#3b82f6" />
          </linearGradient>
        </defs>
        <circle cx={cx} cy={cx} r={r} fill="none" strokeWidth={stroke} className="stroke-panel-2" />
        <circle
          cx={cx}
          cy={cx}
          r={r}
          fill="none"
          stroke={`url(#${id})`}
          strokeWidth={stroke}
          strokeLinecap="round"
          strokeDasharray={c}
          strokeDashoffset={c * (1 - frac)}
          transform={`rotate(-90 ${cx} ${cx})`}
          style={{ transition: "stroke-dashoffset 400ms ease-out" }}
        />
        <text x={cx} y={cx - 4} textAnchor="middle" className="fill-text tnum" style={{ fontSize: size * 0.15, fontWeight: 600 }}>
          {fmtBytes(used)}
        </text>
        <text x={cx} y={cx + size * 0.11} textAnchor="middle" className="fill-muted" style={{ fontSize: size * 0.095 }}>
          {label ?? "used"}
        </text>
      </svg>
    </div>
  );
}

function niceScale(n: number): number {
  const floor = 1024 ** 3;
  if (!isFinite(n) || n <= floor) return floor;
  const p = 10 ** Math.floor(Math.log10(n));
  const f = n / p;
  return (f <= 1 ? 1 : f <= 2 ? 2 : f <= 5 ? 5 : 10) * p;
}

/** Line chart of upload/download speeds (or byte counts) per sample. */
export function Sparkline({
  samples,
  height = 72,
  className,
  format = fmtBytes,
}: {
  samples: SpeedSample[];
  height?: number;
  className?: string;
  format?: (n: number) => string;
}) {
  const id = useId();
  const width = 600;
  const pad = 4;
  const max = Math.max(1, ...samples.map((s) => Math.max(s.up, s.down)));
  const n = samples.length;
  const x = (i: number) => (n <= 1 ? pad : pad + (i / (n - 1)) * (width - pad * 2));
  const y = (v: number) => height - pad - (v / max) * (height - pad * 2);
  const line = (pick: (s: SpeedSample) => number) =>
    n === 0 ? "" : samples.map((s, i) => `${i === 0 ? "M" : "L"}${x(i).toFixed(1)},${y(pick(s)).toFixed(1)}`).join(" ");
  const up = line((s) => s.up);
  const down = line((s) => s.down);
  const idle = samples.every((s) => s.up === 0 && s.down === 0);

  return (
    <div className={cn("w-full", className)}>
      <svg viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none" style={{ height }} className="w-full" role="img" aria-label="Transfer speed over time">
        <defs>
          <linearGradient id={`${id}-d`} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="#3b82f6" stopOpacity="0.35" />
            <stop offset="100%" stopColor="#3b82f6" stopOpacity="0" />
          </linearGradient>
        </defs>
        {[0.25, 0.5, 0.75].map((f) => (
          <line key={f} x1={0} x2={width} y1={height * f} y2={height * f} className="stroke-border" strokeDasharray="3 5" strokeWidth={1} />
        ))}
        {n > 1 && (
          <path d={`${down} L${x(n - 1)},${height} L${x(0)},${height} Z`} fill={`url(#${id}-d)`} />
        )}
        {down && <path d={down} fill="none" stroke="#3b82f6" strokeWidth={2} vectorEffect="non-scaling-stroke" strokeLinejoin="round" />}
        {up && <path d={up} fill="none" stroke="#7c3aed" strokeWidth={2} vectorEffect="non-scaling-stroke" strokeLinejoin="round" />}
      </svg>
      <div className="mt-1 flex items-center justify-between text-2xs text-muted">
        <div className="flex items-center gap-3">
          <span className="inline-flex items-center gap-1">
            <span className="h-2 w-2 rounded-full" style={{ background: "#7c3aed" }} /> Up
          </span>
          <span className="inline-flex items-center gap-1">
            <span className="h-2 w-2 rounded-full" style={{ background: "#3b82f6" }} /> Down
          </span>
        </div>
        <span className="tnum">{idle ? "Idle" : `Peak ${format(max)}`}${samples.length > 0 ? ` · ${samples.length} samples` : ""}</span>
      </div>
    </div>
  );
}

/** Stacked bar chart (upload + download) per bucket. */
export function BarChart({
  samples,
  height = 140,
  className,
}: {
  samples: SpeedSample[];
  height?: number;
  className?: string;
}) {
  const width = 600;
  const pad = 6;
  const max = Math.max(1, ...samples.map((s) => s.up + s.down));
  const n = samples.length;
  const slot = (width - pad * 2) / Math.max(1, n);
  const barW = Math.max(4, Math.min(48, slot * 0.6));
  const total = samples.reduce((a, s) => a + s.up + s.down, 0);

  return (
    <div className={cn("w-full", className)}>
      <svg viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none" className="w-full" style={{ height }} role="img" aria-label="Transferred bytes per day">
        <line x1={0} x2={width} y1={height - pad} y2={height - pad} className="stroke-border" strokeWidth={1} vectorEffect="non-scaling-stroke" />
        {samples.map((s, i) => {
          const h = ((s.up + s.down) / max) * (height - pad * 2);
          const upH = ((s.up / Math.max(1, s.up + s.down)) * h);
          const x = pad + i * slot + (slot - barW) / 2;
          const yTop = height - pad - h;
          return (
            <g key={i}>
              {s.down > 0 && <rect x={x} y={yTop + upH} width={barW} height={Math.max(0, h - upH)} rx={3} fill="#3b82f6" />}
              {s.up > 0 && <rect x={x} y={yTop} width={barW} height={upH} rx={3} fill="#7c3aed" />}
            </g>
          );
        })}
      </svg>
      <div className="mt-1 flex items-center justify-between text-2xs text-muted">
        <div className="flex items-center gap-3">
          <span className="inline-flex items-center gap-1">
            <span className="h-2 w-2 rounded-sm" style={{ background: "#7c3aed" }} /> Uploaded
          </span>
          <span className="inline-flex items-center gap-1">
            <span className="h-2 w-2 rounded-sm" style={{ background: "#3b82f6" }} /> Downloaded
          </span>
        </div>
        <span className="tnum">{fmtBytes(total)} in {n} day{n === 1 ? "" : "s"}</span>
      </div>
    </div>
  );
}
