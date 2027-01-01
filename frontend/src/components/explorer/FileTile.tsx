import { FolderOpen, Loader2, Pin } from "lucide-react";
import type { DragEvent, MouseEvent } from "react";
import { cn } from "../../lib/utils";
import { fmtBytes, relTime } from "../../lib/format";
import { extOf } from "../../lib/fileTypes";
import { FileIcon, FavoriteMark } from "../FileIcon";
import type { NodeDto } from "../../lib/types";

export type ViewMode = "grid" | "list" | "compact";

/** Row pitch (including gap) for each view; the virtualizer positions rows on this grid. */
export const ROW_HEIGHT: Record<ViewMode, number> = { list: 50, compact: 36, grid: 128 };
export const GRID = { cardW: 148, cardH: 120, gap: 10 };

export const NAME_ONLY = "grid grid-cols-[minmax(0,1fr)_92px_150px] items-center gap-3";
export const NAME_ONLY_COMPACT = "grid grid-cols-[minmax(0,1fr)_92px] items-center gap-3";

export interface TileHandlers {
  onClick: (e: MouseEvent) => void;
  onDoubleClick: (e: MouseEvent) => void;
  onContextMenu: (e: MouseEvent) => void;
}

interface TileProps extends TileHandlers {
  node: NodeDto;
  view: ViewMode;
  selected: boolean;
  privacy: boolean;
  busy: boolean;
  /** True while an internal drag hovers this folder. */
  dragOver: boolean;
  draggable: boolean;
  onDragStart: (e: DragEvent) => void;
  onDragOver: (e: DragEvent) => void;
  onDragLeave: () => void;
  onDrop: (e: DragEvent) => void;
}

const BASE = "group relative w-full cursor-default select-none text-left transition duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-b/70";
const PICKED = "bg-accent/15 ring-1 ring-inset ring-accent-b/45";
const IDLE = "hover:bg-panel-2";

export function FileTile(props: TileProps) {
  const { node, view } = props;
  const name = props.privacy ? "••••••••" : node.name;
  const isFolder = node.kind === "folder";
  const dragProps = {
    draggable: props.draggable,
    onDragStart: props.onDragStart,
    onDragOver: (e: DragEvent) => {
      if (!isFolder) return;
      e.preventDefault();
      e.dataTransfer.dropEffect = "move";
      props.onDragOver(e);
    },
    onDragLeave: props.onDragLeave,
    onDrop: props.onDrop,
  };

  const icon = <FileIcon node={node} size={view === "grid" ? 34 : view === "list" ? 20 : 16} />;
  const label = (
    <span className={cn("min-w-0 flex-1 truncate", view === "compact" ? "text-xs" : "text-sm", props.selected ? "font-medium" : "")} title={props.privacy ? undefined : node.name}>
      {name}
    </span>
  );
  const size = <span className="tnum text-xs text-muted">{isFolder ? "—" : fmtBytes(node.size)}</span>;

  if (view === "grid") {
    return (
      <div
        role="button"
        tabIndex={-1}
        aria-selected={props.selected}
        onClick={props.onClick}
        onDoubleClick={props.onDoubleClick}
        onContextMenu={props.onContextMenu}
        {...dragProps}
        style={{ width: GRID.cardW, height: GRID.cardH }}
        className={cn(BASE, "flex flex-col items-center rounded-xl border p-3 text-center", props.selected ? cn(PICKED, "border-accent-b/50") : cn(IDLE, "border-transparent"), props.dragOver && "border-accent-b bg-accent/10 ring-2 ring-accent-b/60")}
      >
        <div className="relative mb-2 mt-1">{icon}{node.favorite && isFolder === false && <FavoriteMark className="absolute -right-1.5 -top-1" />}{node.offline && <Pin size={11} className="absolute -bottom-1 -left-1 text-success" />}</div>
        <span className="line-clamp-2 w-full break-words text-xs leading-snug">{name}</span>
        <span className="mt-auto flex w-full items-center justify-between gap-1 text-2xs text-muted">
          <span className="truncate">{props.privacy ? "Hidden" : isFolder ? "Folder" : extOf(node.name).toUpperCase() || "File"}</span>
          <span className="tnum shrink-0">{isFolder ? "" : fmtBytes(node.size)}</span>
        </span>
        {props.busy && <BusyOverlay />}
      </div>
    );
  }

  const template = view === "list" ? NAME_ONLY : NAME_ONLY_COMPACT;
  return (
    <div
      role="button"
      tabIndex={-1}
      aria-selected={props.selected}
      onClick={props.onClick}
      onDoubleClick={props.onDoubleClick}
      onContextMenu={props.onContextMenu}
      {...dragProps}
      className={cn(BASE, "rounded-lg px-3", template, view === "compact" ? "h-8" : "h-[42px]", props.selected ? PICKED : IDLE, props.dragOver && "ring-2 ring-accent-b/60")}
    >
      <div className="flex min-w-0 items-center gap-3">
        <div className="relative shrink-0">
          {icon}
          {node.offline && <Pin size={10} className="absolute -bottom-0.5 -left-1 text-success" />}
        </div>
        {label}
        {node.favorite && !isFolder && <FavoriteMark />}
        {node.status === "conflict" && <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-danger" title="Conflict" />}
        {props.busy && <Loader2 size={14} className="shrink-0 animate-spin text-muted" />}
      </div>
      {size}
      {view === "list" && <span className="truncate text-xs text-muted">{relTime(node.mtime)}</span>}
    </div>
  );
}

function BusyOverlay() {
  return (
    <div className="absolute inset-0 flex items-center justify-center rounded-xl bg-bg/60">
      <Loader2 size={18} className="animate-spin text-accent" />
    </div>
  );
}

/** Drop hint shown over the empty area of a folder when files are dragged onto it. */
export function DropHint({ label }: { label: string }) {
  return (
    <div className="pointer-events-none absolute inset-3 z-10 flex items-center justify-center rounded-xl border-2 border-dashed border-accent-b/70 bg-accent/10 text-sm font-medium text-accent backdrop-blur-[1px]">
      <FolderOpen size={18} className="mr-2" />
      {label}
    </div>
  );
}
