import { useHotkeys } from "./useHotkeys";
import type { SelectionApi } from "./useSelection";
import type { NodeDto } from "../lib/types";

export interface ExplorerHotkeys {
  enabled: boolean;
  selection: SelectionApi<NodeDto>;
  onDelete: () => void;
  onRename: () => void;
  onOpen: () => void;
  onEscape: () => void;
}

/**
 * Explorer keyboard: Delete removes, F2 renames, Enter opens, Escape clears the
 * selection, Ctrl/Cmd+A selects all, Up/Down move the selection.
 */
export function useExplorerHotkeys(h: ExplorerHotkeys): void {
  useHotkeys((e, { typing, mod }) => {
    if (typing || !h.enabled) return;
    const selection = h.selection;
    if (mod && e.key.toLowerCase() === "a") {
      e.preventDefault();
      selection.selectAll();
      return;
    }
    if (mod) return;
    if (e.key === "Escape") {
      h.onEscape();
      return;
    }
    if (e.key === "Delete") {
      if (selection.selected.size > 0) h.onDelete();
      return;
    }
    if (e.key === "F2") {
      e.preventDefault();
      if (selection.selected.size === 1) h.onRename();
      return;
    }
    if (e.key === "Enter") {
      if (selection.selected.size === 1) h.onOpen();
      return;
    }
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      selection.move(e.key === "ArrowDown" ? 1 : -1);
    }
  });
}
