import { Copy, Download, Eye, FolderInput, Pencil, Pin, PinOff, Scissors, Star, StarOff, Trash2, X } from "lucide-react";
import { IconButton } from "../Button";
import { plural } from "../../lib/format";
import type { NodeDto } from "../../lib/types";

export interface SelectionBarProps {
  nodes: NodeDto[];
  /** Items waiting to be pasted, or null when the clipboard is empty. */
  clipboardCount: number;
  /** Cut/copy/rename are only available inside My Drive. */
  allowStructure: boolean;
  busy: boolean;
  onClear: () => void;
  onCut: () => void;
  onCopy: () => void;
  onPaste: () => void;
  onRename: () => void;
  onDelete: () => void;
  onDownload: () => void;
  onFavorite: () => void;
  onPin: () => void;
  onProperties: () => void;
}

/** Contextual toolbar shown while one or more items are selected. */
export function SelectionBar(p: SelectionBarProps) {
  const { nodes } = p;
  const single = nodes.length === 1;
  const allFavorite = nodes.every((n) => n.favorite);
  const allPinned = nodes.every((n) => n.offline);

  return (
    <div className="flex animate-fade-in items-center gap-1 rounded-xl border border-border bg-panel-2/70 px-2 py-1.5" role="toolbar" aria-label="Selected items">
      <IconButton label="Clear selection" icon={<X size={16} />} onClick={p.onClear} />
      <span className="mr-1 px-1 text-sm font-medium">{plural(nodes.length, "item")} selected</span>
      <Divider />
      <IconButton label="Download" icon={<Download size={16} />} onClick={p.onDownload} disabled={p.busy} />
      {p.allowStructure && (
        <>
          <IconButton label="Cut" icon={<Scissors size={16} />} onClick={p.onCut} />
          <IconButton label="Copy" icon={<Copy size={16} />} onClick={p.onCopy} />
          <IconButton label={`Paste ${p.clipboardCount > 0 ? `${plural(p.clipboardCount, "item")} here` : ""}`.trim()} icon={<FolderInput size={16} />} onClick={p.onPaste} disabled={p.clipboardCount === 0 || p.busy} />
          <IconButton label="Rename (F2)" icon={<Pencil size={16} />} onClick={p.onRename} disabled={!single || p.busy} />
        </>
      )}
      <IconButton label={allFavorite ? "Remove from favorites" : "Add to favorites"} icon={allFavorite ? <StarOff size={16} /> : <Star size={16} />} onClick={p.onFavorite} disabled={p.busy} />
      <IconButton label={allPinned ? "Unpin from offline" : "Pin for offline"} icon={allPinned ? <PinOff size={16} /> : <Pin size={16} />} onClick={p.onPin} disabled={p.busy} />
      <IconButton label="Properties" icon={<Eye size={16} />} onClick={p.onProperties} disabled={!single} />
      <Divider />
      <IconButton label="Delete (Del)" variant="danger" icon={<Trash2 size={16} />} onClick={p.onDelete} disabled={p.busy} />
    </div>
  );
}

function Divider() {
  return <span className="mx-1 h-5 w-px bg-border" />;
}
