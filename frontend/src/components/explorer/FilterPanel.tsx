import type { SearchFilters } from "../../lib/types";
import { Select } from "../Input";

export interface FilterState {
  kind: "" | "file" | "folder";
  minSizeMb: string;
  maxSizeMb: string;
  modified: "" | "today" | "week" | "month" | "year";
  extension: string;
  favoritesOnly: boolean;
}

export const EMPTY_FILTERS: FilterState = { kind: "", minSizeMb: "", maxSizeMb: "", modified: "", extension: "", favoritesOnly: false };

export function hasFilters(f: FilterState): boolean {
  return f.kind !== "" || f.minSizeMb !== "" || f.maxSizeMb !== "" || f.modified !== "" || f.extension !== "" || f.favoritesOnly;
}

/** Converts the form into the backend SearchFilters (bytes, epoch millis). */
export function buildFilters(f: FilterState): SearchFilters {
  const DAY = 86_400_000;
  const now = Date.now();
  const after =
    f.modified === "today" ? now - DAY : f.modified === "week" ? now - 7 * DAY : f.modified === "month" ? now - 30 * DAY : f.modified === "year" ? now - 365 * DAY : null;
  const mb = (v: string) => (v.trim() === "" || !Number.isFinite(Number(v)) ? null : Math.max(0, Math.round(Number(v) * 1024 * 1024)));
  return {
    kind: f.kind || null,
    minSize: mb(f.minSizeMb),
    maxSize: mb(f.maxSizeMb),
    modifiedAfter: after,
    modifiedBefore: null,
    extension: f.extension.trim() ? f.extension.trim().replace(/^\./, "").toLowerCase() : null,
    favoritesOnly: f.favoritesOnly,
    folder: null,
  };
}

/** Search filter form: kind, size range, modified range, extension and favorites-only. */
export function FilterPanel({ value, onChange }: { value: FilterState; onChange: (next: FilterState) => void }) {
  const set = (patch: Partial<FilterState>) => onChange({ ...value, ...patch });
  return (
    <div className="mb-3 grid animate-fade-in grid-cols-2 gap-2 rounded-xl border border-border bg-panel p-3 md:grid-cols-3 xl:grid-cols-6">
      <Select aria-label="Kind" value={value.kind} onChange={(e) => set({ kind: e.target.value as FilterState["kind"] })}>
        <option value="">Any kind</option>
        <option value="file">Files</option>
        <option value="folder">Folders</option>
      </Select>
      <input className="input-base" aria-label="Minimum size in MB" placeholder="Min MB" inputMode="decimal" value={value.minSizeMb} onChange={(e) => set({ minSizeMb: e.target.value })} />
      <input className="input-base" aria-label="Maximum size in MB" placeholder="Max MB" inputMode="decimal" value={value.maxSizeMb} onChange={(e) => set({ maxSizeMb: e.target.value })} />
      <Select aria-label="Modified" value={value.modified} onChange={(e) => set({ modified: e.target.value as FilterState["modified"] })}>
        <option value="">Any time</option>
        <option value="today">Today</option>
        <option value="week">Last 7 days</option>
        <option value="month">Last 30 days</option>
        <option value="year">Last year</option>
      </Select>
      <input className="input-base" aria-label="Extension" placeholder="ext (e.g. pdf)" value={value.extension} onChange={(e) => set({ extension: e.target.value })} />
      <label className="flex items-center gap-2 rounded-lg border border-border bg-bg px-3 text-sm">
        <input type="checkbox" checked={value.favoritesOnly} onChange={(e) => set({ favoritesOnly: e.target.checked })} className="accent-[#3b82f6]" />
        Favorites only
      </label>
    </div>
  );
}

