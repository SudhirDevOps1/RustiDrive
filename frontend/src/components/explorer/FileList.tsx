import { useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { ArrowDown, ArrowUp, FolderOpen, type LucideIcon } from "lucide-react";
import { cn } from "../../lib/utils";
import { useVirtualList } from "../../hooks/useVirtualList";
import type { SelectionApi } from "../../hooks/useSelection";
import { EmptyState, ErrorState, Skeleton } from "../Card";
import { FileTile, GRID, ROW_HEIGHT, type ViewMode } from "./FileTile";
import type { NodeDto } from "../../lib/types";

export type SortField = "name" | "size" | "modified";
export interface SortState {
  field: SortField;
  dir: "asc" | "desc";
}

export const DEFAULT_SORT: SortState = { field: "name", dir: "asc" };

function compareText(a: string, b: string): number {
  return a.localeCompare(b, undefined, { numeric: true, sensitivity: "base" });
}

/** Folders first, then by the chosen field. */
export function sortNodes(nodes: NodeDto[], sort: SortState): NodeDto[] {
  const sign = sort.dir === "asc" ? 1 : -1;
  return [...nodes].sort((a, b) => {
    if (a.kind === "folder" && b.kind !== "folder") return -1;
    if (b.kind === "folder" && a.kind !== "folder") return 1;
    if (sort.field === "size") return sign * (a.size - b.size) || compareText(a.name, b.name);
    if (sort.field === "modified") return sign * (a.mtime - b.mtime) || compareText(a.name, b.name);
    return sign * compareText(a.name, b.name);
  });
}

export interface FileListProps {
  items: NodeDto[];
  view: ViewMode;
  selection: SelectionApi<NodeDto>;
  privacy: boolean;
  loading: boolean;
  error: string | null;
  offline?: boolean;
  onRetry?: () => void;
  isBusy: (path: string) => boolean;
  onOpen: (node: NodeDto) => void;
  onContext: (node: NodeDto | null, x: number, y: number) => void;
  /** Enables internal drag & drop of the selected items into folders. */
  onMoveInto?: (destDir: string, paths: string[]) => void;
  emptyIcon?: LucideIcon;
  emptyTitle?: string;
  emptyDescription?: string;
}

/**
 * File list for grid / list / compact views with a hand-rolled window: the inner box is
 * `totalHeight` tall and only the rows intersecting the viewport are mounted (always
 * for lists above 200 rows, never for short ones).
 */
export function FileList(p: FileListProps) {
  const { items, view, selection } = p;
  const [over, setOver] = useState<number | null>(null);
  const [dragging, setDragging] = useState(false);
  const dragPaths = useRef<string[]>([]);

  const rowHeight = view === "grid" ? GRID.cardH + GRID.gap : ROW_HEIGHT[view];
  // Grid rows wrap at the measured container width.
  const [width, setWidth] = useState(0);
  const cols = Math.max(1, Math.floor((width + GRID.gap) / (GRID.cardW + GRID.gap)));
  const rowCount = view === "grid" ? Math.ceil(items.length / cols) : items.length;
  const v = useVirtualList(rowCount, rowHeight);

  useEffect(() => {
    const el = v.ref.current;
    if (!el) return;
    const measure = () => setWidth(el.clientWidth);
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [v.ref, view]);

  const rows = useMemo(() => {
    const out: NodeDto[][] = [];
    for (let i = v.start; i < v.end && i < rowCount; i++) {
      out.push(view === "grid" ? items.slice(i * cols, (i + 1) * cols) : [items[i]]);
    }
    return out;
  }, [items, v.start, v.end, rowCount, view, cols]);

  const blank = {
    onClick: () => selection.clear(),
    onContextMenu: (e: MouseEvent) => p.onContext(null, e.clientX, e.clientY),
  };

  if (p.loading && items.length === 0) return <ListSkeleton view={view} />;
  if (p.error) return <ErrorState message={p.error} onRetry={p.onRetry} offline={p.offline} />;
  if (items.length === 0) {
    const Icon = p.emptyIcon ?? FolderOpen;
    return (
      <div className="flex h-full items-center justify-center p-6" {...blank}>
        <EmptyState
          icon={Icon}
          title={p.emptyTitle ?? "This folder is empty"}
          description={p.emptyDescription ?? "Drop files here, use Upload, or create a new folder."}
        />
      </div>
    );
  }

  return (
    <div ref={v.ref} onScroll={v.onScroll} className="relative h-full overflow-auto px-3 pb-4" {...blank}>
      <div className="relative" style={{ height: v.totalHeight }}>
        {rows.map((row, ri) => {
          const index = v.start + ri;
          return (
            <div
              key={row[0] ? `${row[0].id}:${row[0].path}` : index}
              className={view === "grid" ? "flex gap-[10px]" : ""}
              style={{ position: "absolute", left: 0, right: 0, top: index * rowHeight, height: rowHeight }}
            >
              {row.map((node) => (
                <FileTile
                  key={`${node.id}:${node.path}`}
                  node={node}
                  view={view}
                  selected={selection.has(node.id)}
                  privacy={p.privacy}
                  busy={p.isBusy(node.path)}
                  dragOver={over === node.id}
                  draggable={!!p.onMoveInto}
                  onClick={(e) => selection.click(node.id, e)}
                  onDoubleClick={() => p.onOpen(node)}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    if (!selection.has(node.id)) selection.only(node.id);
                    p.onContext(node, e.clientX, e.clientY);
                  }}
                  onDragStart={(e) => {
                    dragPaths.current = selection.has(node.id) ? selection.items.map((n) => n.path) : [node.path];
                    e.dataTransfer.setData("application/x-rustidrive-paths", JSON.stringify(dragPaths.current));
                    e.dataTransfer.effectAllowed = "move";
                    setDragging(true);
                  }}
                  onDragOver={() => setOver(node.id)}
                  onDragLeave={() => setOver((cur) => (cur === node.id ? null : cur))}
                  onDrop={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    setOver(null);
                    setDragging(false);
                    const paths = dragPaths.current.filter((path) => path !== node.path);
                    if (paths.length > 0) p.onMoveInto?.(node.path, paths);
                  }}
                />
              ))}
            </div>
          );
        })}
      </div>
      {dragging && (
        <div
          className="absolute inset-0 z-20"
          onDragEnd={() => setDragging(false)}
          onDragLeave={(e) => {
            if (e.currentTarget === e.target) setDragging(false);
          }}
          onDrop={(e) => {
            e.preventDefault();
            setDragging(false);
          }}
        >
          <div className="pointer-events-none absolute top-2 left-1/2 -translate-x-1/2 rounded-full bg-panel px-3 py-1 text-xs text-muted shadow-pop">
            Drag onto a folder to move into it
          </div>
        </div>
      )}
    </div>
  );
}

function ListSkeleton({ view }: { view: ViewMode }) {
  const n = view === "grid" ? 10 : 8;
  return (
    <div className={cn("p-3", view === "grid" && "flex flex-wrap gap-[10px]")} aria-busy="true">
      {Array.from({ length: n }, (_, i) => (
        <Skeleton key={i} className={view === "grid" ? "h-[120px] w-[148px]" : "mb-2 h-[42px] w-full"} />
      ))}
    </div>
  );
}

/** Clickable column headers for list / compact views. */
export function ListHeader({ sort, onSort, view }: { sort: SortState; onSort: (s: SortState) => void; view: ViewMode }) {
  const cell = (field: SortField, label: string) => {
    const active = sort.field === field;
    return (
      <button
        type="button"
        onClick={() => onSort({ field, dir: active && sort.dir === "asc" ? "desc" : "asc" })}
        className={cn("inline-flex w-full items-center gap-1 rounded px-1 py-0.5 text-xs font-medium transition hover:text-text", active ? "text-text" : "text-muted")}
      >
        {label}
        {active && (sort.dir === "asc" ? <ArrowUp size={12} /> : <ArrowDown size={12} />)}
      </button>
    );
  };
  return (
    <div className={cn("border-b border-border px-3 pb-2 text-xs", view === "list" ? "grid grid-cols-[minmax(0,1fr)_92px_150px] gap-3" : "grid grid-cols-[minmax(0,1fr)_92px] gap-3")}>
      {cell("name", "Name")}
      {cell("size", "Size")}
      {view === "list" && cell("modified", "Modified")}
    </div>
  );
}
