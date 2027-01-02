const UNITS = ["B", "KB", "MB", "GB", "TB", "PB"];

export function fmtBytes(n: number | null | undefined, digits = 1): string {
  if (n === null || n === undefined || !isFinite(n) || n < 0) return "—";
  if (n === 0) return "0 B";
  const i = Math.min(UNITS.length - 1, Math.floor(Math.log(n) / Math.log(1024)));
  const v = n / 1024 ** i;
  return `${i === 0 || v >= 100 ? v.toFixed(0) : v.toFixed(digits)} ${UNITS[i]}`;
}

export function fmtSpeed(bytesPerSec: number | null | undefined): string {
  if (!bytesPerSec || !isFinite(bytesPerSec)) return "—";
  return `${fmtBytes(bytesPerSec)}/s`;
}

/** Accepts both seconds and milliseconds since the epoch. */
export function toMs(v: number | null | undefined): number | null {
  if (v === null || v === undefined || !isFinite(v) || v <= 0) return null;
  return v < 1e11 ? v * 1000 : v;
}

export function relTime(v: number | null | undefined, now = Date.now()): string {
  const ms = toMs(v);
  if (ms === null) return "Never";
  const diff = Math.max(0, now - ms);
  if (diff < 45_000) return "Just now";
  if (diff < 3_600_000) return `${Math.max(1, Math.round(diff / 60_000))} min ago`;
  if (diff < 86_400_000) return `${Math.round(diff / 3_600_000)} h ago`;
  if (diff < 172_800_000) return "Yesterday";
  if (diff < 7 * 86_400_000) return `${Math.round(diff / 86_400_000)} d ago`;
  return fmtDate(ms);
}

export function fmtDate(v: number | null | undefined): string {
  const ms = toMs(v);
  if (ms === null) return "—";
  return new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

export function fmtDuration(totalSeconds: number | null | undefined): string {
  if (totalSeconds === null || totalSeconds === undefined || !isFinite(totalSeconds) || totalSeconds < 0) return "—";
  const s = Math.round(totalSeconds);
  if (s < 60) return `${s}s`;
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  if (h > 0) return `${h}h ${m.toString().padStart(2, "0")}m`;
  return `${m}m ${r.toString().padStart(2, "0")}s`;
}

export function pct(done: number, total: number): number {
  if (!total || total <= 0) return 0;
  return Math.max(0, Math.min(100, Math.round((done / total) * 100)));
}

export function fmtCount(n: number | null | undefined): string {
  if (n === null || n === undefined || !isFinite(n)) return "—";
  return new Intl.NumberFormat().format(n);
}

export function initials(name: string | null | undefined): string {
  const parts = (name ?? "").trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return "?";
  return parts.slice(0, 2).map((p) => p[0]?.toUpperCase() ?? "").join("");
}

/** `3 files`, `1 folder`: the count followed by the pluralised noun. */
export function plural(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

// ------------------------------------------------------------------ paths

export const ROOT = "/";

export function baseName(path: string): string {
  const p = path.replace(/\/+$/, "");
  const i = p.lastIndexOf("/");
  return i < 0 ? p : p.slice(i + 1);
}

export function parentOf(path: string): string {
  const p = path.replace(/\/+$/, "");
  const i = p.lastIndexOf("/");
  if (i <= 0) return ROOT;
  return p.slice(0, i);
}

export function joinPath(dir: string, name: string): string {
  const d = dir.replace(/\/+$/, "");
  return d === "" || d === ROOT ? `/${name}` : `${d}/${name}`;
}

export function pathSegments(path: string): { label: string; path: string }[] {
  const out = [{ label: "My Drive", path: ROOT }];
  let cur = "";
  for (const seg of path.split("/").filter(Boolean)) {
    cur += `/${seg}`;
    out.push({ label: seg, path: cur });
  }
  return out;
}

export function clamp(n: number, lo: number, hi: number): number {
  return Math.max(lo, Math.min(hi, n));
}

/** Compact hex digest for tables. */
export function shortHash(h: string | null | undefined, keep = 10): string {
  if (!h) return "Not computed";
  return h.length > keep * 2 + 1 ? `${h.slice(0, keep)}…${h.slice(-4)}` : h;
}
