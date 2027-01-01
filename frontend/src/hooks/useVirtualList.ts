import { useEffect, useRef, useState, type RefObject } from "react";

export interface VirtualList {
  ref: RefObject<HTMLDivElement>;
  onScroll: (event: { currentTarget: { scrollTop: number } }) => void;
  /** First row index to render (inclusive). */
  start: number;
  /** Last row index to render (exclusive). */
  end: number;
  /** Total scroll height in pixels. */
  totalHeight: number;
  /** Visible width of the scroll container in pixels. */
  width: number;
  virtualized: boolean;
}

/**
 * Minimal windowing hook (no library): the caller renders an absolutely positioned
 * inner box of `totalHeight` and only the rows in [start, end).
 * Lists with `threshold` rows or fewer are rendered in full.
 */
export function useVirtualList(rowCount: number, rowHeight: number, threshold = 200): VirtualList {
  const ref = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const virtualized = rowCount > threshold;

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const measure = () => setSize({ width: el.clientWidth, height: el.clientHeight });
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const overscan = 4;
  let start = 0;
  let end = rowCount;
  if (virtualized) {
    start = Math.max(0, Math.floor(scrollTop / rowHeight) - overscan);
    end = Math.min(rowCount, Math.ceil((scrollTop + size.height) / rowHeight) + overscan);
  }

  return {
    ref,
    onScroll: (event) => setScrollTop(event.currentTarget.scrollTop),
    start,
    end,
    totalHeight: rowCount * rowHeight,
    width: size.width,
    virtualized,
  };
}
