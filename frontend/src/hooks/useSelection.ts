import { useCallback, useMemo, useRef, useState } from "react";

export interface ClickModifiers {
  shiftKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
}

export interface SelectionApi<T extends { id: number }> {
  selected: Set<number>;
  /** Items from the ordered list that are currently selected. */
  items: T[];
  has: (id: number) => boolean;
  /** Plain click selects, Ctrl/Cmd-click toggles, Shift-click selects a range from the anchor. */
  click: (id: number, mods: ClickModifiers) => void;
  only: (id: number) => void;
  clear: () => void;
  selectAll: () => void;
  /** Moves the single selection up/down within the ordered list (arrow keys). */
  move: (delta: number) => void;
}

/**
 * Multi-select state machine shared by every file list.
 * `ordered` is the list exactly as rendered, so ranges and arrow keys follow the visible order.
 */
export function useSelection<T extends { id: number }>(ordered: T[]): SelectionApi<T> {
  const [selected, setSelected] = useState<Set<number>>(() => new Set());
  const anchor = useRef<number | null>(null);
  const last = useRef<number | null>(null);
  const orderedRef = useRef(ordered);
  orderedRef.current = ordered;

  const click = useCallback((id: number, mods: ClickModifiers) => {
    const items = orderedRef.current;
    setSelected((prev) => {
      if (mods.shiftKey && anchor.current !== null) {
        const a = items.findIndex((i) => i.id === anchor.current);
        const b = items.findIndex((i) => i.id === id);
        if (a >= 0 && b >= 0) {
          const [lo, hi] = a < b ? [a, b] : [b, a];
          return new Set(items.slice(lo, hi + 1).map((i) => i.id));
        }
      }
      if (mods.ctrlKey || mods.metaKey) {
        const next = new Set(prev);
        if (next.has(id)) next.delete(id);
        else next.add(id);
        return next;
      }
      return new Set([id]);
    });
    if (!mods.shiftKey) anchor.current = id;
    last.current = id;
  }, []);

  const only = useCallback((id: number) => {
    anchor.current = id;
    last.current = id;
    setSelected(new Set([id]));
  }, []);

  const clear = useCallback(() => {
    anchor.current = null;
    last.current = null;
    setSelected(new Set());
  }, []);

  const selectAll = useCallback(() => {
    const items = orderedRef.current;
    anchor.current = items[0]?.id ?? null;
    last.current = items[items.length - 1]?.id ?? null;
    setSelected(new Set(items.map((i) => i.id)));
  }, []);

  const move = useCallback(
    (delta: number) => {
      const items = orderedRef.current;
      if (items.length === 0) return;
      const idx = last.current === null ? -1 : items.findIndex((i) => i.id === last.current);
      const next = idx < 0 ? (delta > 0 ? 0 : items.length - 1) : Math.max(0, Math.min(items.length - 1, idx + delta));
      only(items[next].id);
    },
    [only],
  );

  const items = useMemo(() => ordered.filter((i) => selected.has(i.id)), [ordered, selected]);

  return { selected, items, has: (id) => selected.has(id), click, only, clear, selectAll, move };
}
