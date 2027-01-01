import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { cn } from "../../lib/utils";

export interface MenuItem {
  label: string;
  icon?: ReactNode;
  onSelect: () => void;
  danger?: boolean;
  disabled?: boolean;
  hint?: string;
  /** Renders a divider above this item. */
  separator?: boolean;
}

/** Right-click menu. Closes on outside click, scroll, resize or Escape. */
export function ContextMenu({ x, y, items, onClose }: { x: number; y: number; items: MenuItem[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: x, top: y });

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    setPos({ left: Math.max(8, Math.min(x, window.innerWidth - r.width - 8)), top: Math.max(8, Math.min(y, window.innerHeight - r.height - 8)) });
  }, [x, y]);

  useEffect(() => {
    const close = () => onClose();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    window.addEventListener("click", close);
    window.addEventListener("resize", close);
    window.addEventListener("keydown", onKey);
    window.addEventListener("scroll", close, true);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("resize", close);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("scroll", close, true);
    };
  }, [onClose]);

  return (
    <div className="fixed inset-0 z-30" onContextMenu={(e) => { e.preventDefault(); onClose(); }}>
      <div ref={ref} role="menu" style={{ left: pos.left, top: pos.top }} className="absolute min-w-[210px] animate-pop rounded-xl border border-border bg-panel p-1.5 shadow-pop">
        {items.map((item, i) => (
          <div key={`${item.label}-${i}`}>
            {item.separator && i > 0 && <div className="my-1 h-px bg-border" />}
            <button
              type="button"
              role="menuitem"
              disabled={item.disabled}
              onClick={(e) => {
                e.stopPropagation();
                item.onSelect();
              }}
              className={cn(
                "flex w-full items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-sm transition duration-150",
                "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-b/60",
                item.disabled ? "cursor-not-allowed opacity-40" : item.danger ? "text-danger hover:bg-danger/10" : "hover:bg-panel-2",
              )}
            >
              {item.icon && <span className={cn("shrink-0 text-muted", item.danger && "text-danger")}>{item.icon}</span>}
              <span className="flex-1 truncate">{item.label}</span>
              {item.hint && <span className="text-2xs text-muted">{item.hint}</span>}
            </button>
          </div>
        ))}
      </div>
    </div>
  );
}
