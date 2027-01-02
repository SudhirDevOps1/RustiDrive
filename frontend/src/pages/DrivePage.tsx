import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow, type DragDropEvent } from "@tauri-apps/api/window";
import {
  ArrowDown,
  ArrowLeft,
  ArrowUp,
  ClipboardPaste,
  Copy,
  Download,
  FileUp,
  FolderPlus,
  FolderSymlink,
  List,
  MoreHorizontal,
  Pencil,
  RefreshCw,
  Rows3,
  Scissors,
  Search,
  SlidersHorizontal,
  Trash2,
  Upload,
  X,
  LayoutGrid,
} from "lucide-react";
import { useAppData } from "../hooks/useAppData";
import { useAsync } from "../hooks/useAsync";
import { useDebouncedValue } from "../hooks/useDebouncedValue";
import { useExplorerHotkeys } from "../hooks/useExplorerHotkeys";
import { useHotkeys } from "../hooks/useHotkeys";
import { useNodeActions } from "../hooks/useNodeActions";
import { useSelection } from "../hooks/useSelection";
import { toast } from "../hooks/useToast";
import nav, { cn, errMsg, navigate, registerSearchFocus } from "../lib/utils";
import { ipc } from "../lib/ipc";
import { joinPath, plural as pluralFn } from "../lib/format";
import type { NodeDto } from "../lib/types";
import { Button, IconButton } from "../components/Button";
import { Kbd, Select } from "../components/Input";
import { invalidName, useConfirm, usePrompt } from "../components/Modal";
import { ErrorState } from "../components/Card";
import { Breadcrumbs } from "../components/explorer/Breadcrumbs";
import { ContextMenu, type MenuItem } from "../components/explorer/ContextMenu";
import { DetailsPanel } from "../components/explorer/DetailsPanel";
import { FileList, ListHeader, sortNodes, type SortState } from "../components/explorer/FileList";
import { SelectionBar } from "../components/explorer/SelectionBar";
import { EMPTY_FILTERS, FilterPanel, hasFilters, buildFilters, type FilterState } from "../components/explorer/FilterPanel";
import type { ViewMode } from "../components/explorer/FileTile";

const VIEW_STORAGE_KEY = "rustidrive.view";

function readStoredView(): ViewMode {
  try {
    const v = localStorage.getItem(VIEW_STORAGE_KEY);
    return v === "grid" || v === "compact" || v === "list" ? v : "list";
  } catch {
    return "list";
  }
}

/** My Drive: breadcrumbs, search with filters, multi-select, cut/copy/paste, drag & drop, context menu, details. */
export function DrivePage() {
  const d = useAppData();
  const [path, setPath] = useState<string>(() => nav.pendingDrivePath ?? "/");
  const [history, setHistory] = useState<string[]>([]);
  const [query, setQuery] = useState("");
  const debounced = useDebouncedValue(query, 300);
  const [filters, setFilters] = useState<FilterState>(EMPTY_FILTERS);
  const [showFilters, setShowFilters] = useState(false);
  const [view, setView] = useState<ViewMode>(() => readStoredView());
  const [sort, setSort] = useState<SortState>({ field: "name", dir: "asc" });
  const [clipboard, setClipboard] = useState<{ paths: string[]; mode: "cut" | "copy" } | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; node: NodeDto | null } | null>(null);
  const [pinned, setPinned] = useState<NodeDto | null>(null);
  const [osDrag, setOsDrag] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const pathRef = useRef(path);
  pathRef.current = path;

  const searching = debounced.trim().length > 0;
  const filterKey = JSON.stringify(filters);
  const list = useAsync<NodeDto[]>(
    () => (searching ? ipc.driveSearch(debounced.trim(), buildFilters(filters)) : ipc.driveList(path)),
    [path, debounced, filterKey, d.locked],
  );
  const items = useMemo(() => sortNodes(list.data ?? [], sort), [list.data, sort]);
  const selection = useSelection<NodeDto>(items);
  const actions = useNodeActions(list.reload);
  const { dialog: confirmDialog, confirm } = useConfirm();
  const { dialog: promptDialog, prompt } = usePrompt();

  const single = selection.items.length === 1 ? selection.items[0] : null;
  const details = pinned ?? single;

  // Ctrl/Cmd+K from anywhere focuses this search box.
  useEffect(() => {
    registerSearchFocus(() => {
      searchRef.current?.focus();
      searchRef.current?.select();
    });
    if (nav.pendingSearchFocus) {
      nav.pendingSearchFocus = false;
      window.setTimeout(() => searchRef.current?.focus(), 30);
    }
    return () => registerSearchFocus(null);
  }, []);

  useEffect(() => {
    nav.pendingDrivePath = null;
  }, []);

  useEffect(() => {
    try {
      localStorage.setItem(VIEW_STORAGE_KEY, view);
    } catch {
      // Storage can be unavailable in restricted webviews; the view simply is not persisted then.
    }
  }, [view]);

  // OS drag & drop (Tauri window events) uploads into the open folder.
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    getCurrentWindow()
      .onDragDropEvent((ev) => {
        // Tauri v2 wraps every event: the drag-drop data lives in `ev.payload`.
        const event: DragDropEvent = ev.payload;
        // Synchronous handler: the upload is started without returning its promise.
        if (event.type === "enter") {
          setOsDrag(true);
        } else if (event.type === "leave") {
          setOsDrag(false);
        } else if (event.type === "drop") {
          setOsDrag(false);
          if (event.paths.length > 0) void enqueueUpload(event.paths, pathRef.current, false);
        }
      })
      .then((fn: () => void) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const navigateTo = useCallback((target: string) => {
    setHistory((h) => [...h, pathRef.current]);
    setPath(target);
    selection.clear();
    setPinned(null);
    setQuery("");
    nav.pendingDrivePath = null;
  }, [selection.clear]);

  const goBack = () => {
    setHistory((h) => {
      const prev = h[h.length - 1];
      if (prev !== undefined) setPath(prev);
      return h.slice(0, -1);
    });
    selection.clear();
    setPinned(null);
  };

  const openNode = (node: NodeDto) => {
    if (node.kind === "folder") navigateTo(node.path);
    else setPinned(node);
  };

  const enqueueUpload = async (paths: string[], destDir: string, recursive: boolean) => {
    try {
      await ipc.transferUpload(paths, destDir, recursive);
      toast("success", `${pluralFn(paths.length, "item")} queued for upload`, destDir === "/" ? "Uploading to My Drive" : `Uploading to ${destDir}`, {
        label: "View transfers",
        run: () => navigate("transfers"),
      });
    } catch (e) {
      toast("error", "Upload could not be queued", errMsg(e));
    }
  };

  const run = async (okTitle: string, fn: () => Promise<unknown>): Promise<boolean> => {
    try {
      await fn();
      if (okTitle) toast("success", okTitle);
      await list.reload();
      return true;
    } catch (e) {
      toast("error", "Operation failed", errMsg(e));
      return false;
    }
  };

  const pasteInto = (destDir: string) => {
    if (!clipboard || clipboard.paths.length === 0) return;
    const { paths, mode } = clipboard;
    const op = mode === "cut" ? ipc.driveMove(paths, destDir) : ipc.driveCopy(paths, destDir);
    void run(`${pluralFn(paths.length, "item")} ${mode === "cut" ? "moved" : "copied"} to ${destDir === "/" ? "My Drive" : destDir}`, () => op).then((ok) => {
      if (ok && mode === "cut") setClipboard(null);
    });
  };

  const removeNodes = async (nodes: NodeDto[]) => {
    if (nodes.length === 0) return;
    const ok = await confirm({
      title: `Delete ${pluralFn(nodes.length, "item")}?`,
      message: "The selected items are moved to trash. You can undo this from the notification that follows.",
      confirmLabel: "Delete",
    });
    if (ok) {
      selection.clear();
      setPinned(null);
      await actions.remove(nodes);
    }
  };

  const renameNode = async (node: NodeDto | null) => {
    if (!node) return;
    const name = await prompt({ title: "Rename", label: "New name", defaultValue: node.name, confirmLabel: "Rename", validate: invalidName });
    if (name === null || name === node.name) return;
    await run(`Renamed to ${name}`, () => ipc.driveRename(node.path, name));
  };

  const newFolder = async () => {
    const name = await prompt({ title: "New folder", label: "Folder name", defaultValue: "New folder", confirmLabel: "Create", validate: invalidName });
    if (name === null) return;
    await run(`Folder "${name}" created`, () => ipc.driveMkdir(joinPath(pathRef.current, name)));
  };

  const toggleFavorite = () => {
    const value = !selection.items.every((n) => n.favorite);
    void run("", async () => {
      for (const n of selection.items) await ipc.driveFavorite(n.path, value);
      toast("success", value ? "Added to favorites" : "Removed from favorites");
    });
  };

  const togglePin = () => {
    const value = !selection.items.every((n) => n.offline);
    void run("", async () => {
      for (const n of selection.items) await ipc.drivePinOffline(n.path, value);
      toast("success", value ? "Pinned for offline use" : "Offline pin removed");
    });
  };

  useExplorerHotkeys({
    enabled: !menu,
    selection,
    onDelete: () => void removeNodes(selection.items),
    onRename: () => void renameNode(single),
    onOpen: () => single && openNode(single),
    onEscape: () => {
      selection.clear();
      setPinned(null);
    },
  });

  // Clipboard shortcuts outside text fields: Ctrl/Cmd+X cut, C copy, V paste into the open folder.
  useHotkeys((e, { typing, mod }) => {
    if (typing || !mod) return;
    const key = e.key.toLowerCase();
    if (key === "x" && selection.items.length > 0) {
      e.preventDefault();
      setClipboard({ paths: selection.items.map((n) => n.path), mode: "cut" });
    } else if (key === "c" && selection.items.length > 0) {
      e.preventDefault();
      setClipboard({ paths: selection.items.map((n) => n.path), mode: "copy" });
    } else if (key === "v" && clipboard) {
      e.preventDefault();
      pasteInto(path);
    }
  });

  const openMenu = (node: NodeDto | null, x: number, y: number) => setMenu({ node, x, y });
  const menuNode = menu?.node ?? null;
  const menuItems: MenuItem[] = menuNode
    ? [
        ...(menuNode.kind === "folder" ? [{ label: "Open", icon: <FolderSymlink size={16} />, onSelect: () => openNode(menuNode) }] : []),
        { label: "Download", icon: <Download size={16} />, onSelect: () => void actions.download(selection.items) },
        { separator: true, label: "Cut", icon: <Scissors size={16} />, onSelect: () => setClipboard({ paths: selection.items.map((n) => n.path), mode: "cut" }) },
        { label: "Copy", icon: <Copy size={16} />, onSelect: () => setClipboard({ paths: selection.items.map((n) => n.path), mode: "copy" }) },
        {
          label: "Paste into folder",
          icon: <ClipboardPaste size={16} />,
          disabled: !clipboard || menuNode.kind !== "folder",
          onSelect: () => pasteInto(menuNode.path),
        },
        {
          label: "Rename",
          icon: <Pencil size={16} />,
          disabled: selection.items.length !== 1,
          hint: "F2",
          onSelect: () => void renameNode(menuNode),
        },
        { separator: true, label: "Delete", icon: <Trash2 size={16} />, danger: true, hint: "Del", onSelect: () => void removeNodes(selection.items) },
      ]
    : [
        { label: "Upload files here", icon: <Upload size={16} />, onSelect: () => void actions.upload(path, "files") },
        { label: "Upload folder", icon: <FileUp size={16} />, onSelect: () => void actions.upload(path, "folder") },
        { label: "New folder", icon: <FolderPlus size={16} />, onSelect: () => void newFolder() },
        { separator: true, label: "Paste", icon: <ClipboardPaste size={16} />, disabled: !clipboard, hint: "Ctrl+V", onSelect: () => pasteInto(path) },
        { separator: true, label: "Select all", icon: <List size={16} />, hint: "Ctrl+A", onSelect: () => selection.selectAll() },
        { label: "Refresh", icon: <RefreshCw size={16} />, onSelect: () => void list.reload() },
      ];

  const busySelection = selection.items.some((n) => actions.isBusy(n.path));

  return (
    <div className="flex h-full">
      <div className="relative flex min-w-0 flex-1 flex-col">
        {/* Toolbar */}
        <div className="flex flex-wrap items-center gap-2 pb-3">
          <IconButton label="Back" icon={<ArrowLeft size={18} />} onClick={goBack} disabled={history.length === 0} />
          {searching ? (
            <div className="flex min-w-0 items-center gap-2 text-sm text-muted">
              <Search size={16} />
              <span>
                {items.length} results for <span className="text-text">{debounced.trim()}</span>
              </span>
              <IconButton label="Clear search" icon={<X size={16} />} onClick={() => setQuery("")} />
            </div>
          ) : (
            <Breadcrumbs path={path} onNavigate={navigateTo} />
          )}
          <div className="flex-1" />
          <div className="relative w-64">
            <input
              ref={searchRef}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") setQuery("");
              }}
              placeholder="Search drive"
              aria-label="Search drive"
              className="input-base pr-14 pl-9"
            />
            <Search size={16} className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-muted" />
            <span className="pointer-events-none absolute top-1/2 right-2 flex -translate-y-1/2 gap-1">
              <Kbd>Ctrl</Kbd>
              <Kbd>K</Kbd>
            </span>
          </div>
          <IconButton
            label="Search filters"
            icon={<SlidersHorizontal size={18} />}
            active={showFilters || hasFilters(filters)}
            onClick={() => setShowFilters((v) => !v)}
          />
        </div>

        {showFilters && <FilterPanel value={filters} onChange={setFilters} />}

        {/* Actions row */}
        <div className="flex flex-wrap items-center gap-2 pb-3">
          {selection.items.length > 0 ? (
            <SelectionBar
              nodes={selection.items}
              clipboardCount={clipboard?.paths.length ?? 0}
              allowStructure
              busy={busySelection}
              onClear={() => {
                selection.clear();
                setPinned(null);
              }}
              onCut={() => setClipboard({ paths: selection.items.map((n) => n.path), mode: "cut" })}
              onCopy={() => setClipboard({ paths: selection.items.map((n) => n.path), mode: "copy" })}
              onPaste={() => pasteInto(path)}
              onRename={() => void renameNode(single)}
              onDelete={() => void removeNodes(selection.items)}
              onDownload={() => void actions.download(selection.items)}
              onFavorite={() => void toggleFavorite()}
              onPin={() => void togglePin()}
              onProperties={() => single && setPinned(single)}
            />
          ) : (
            <>
              <span className="text-sm text-muted">
                {list.data ? `${pluralFn(items.length, "item")}${searching ? "" : " in this folder"}` : "Loading…"}
              </span>
              {clipboard && (
                <button type="button" onClick={() => pasteInto(path)} className="ml-2 inline-flex items-center gap-1 rounded-full border border-accent-b/40 bg-accent/10 px-2.5 py-1 text-xs font-medium text-accent transition hover:bg-accent/20">
                  <ClipboardPaste size={14} /> Paste {pluralFn(clipboard.paths.length, "item")} here
                </button>
              )}
            </>
          )}
          <div className="flex-1" />
          {view !== "grid" && (
            <Select aria-label="Sort by" className="w-36" value={sort.field} onChange={(e) => setSort({ field: e.target.value as SortState["field"], dir: sort.dir })}>
              <option value="name">Name</option>
              <option value="size">Size</option>
              <option value="modified">Modified</option>
            </Select>
          )}
          <IconButton label={sort.dir === "asc" ? "Ascending" : "Descending"} icon={sort.dir === "asc" ? <ArrowUp size={16} /> : <ArrowDown size={16} />} onClick={() => setSort({ ...sort, dir: sort.dir === "asc" ? "desc" : "asc" })} />
          <div className="flex items-center rounded-lg border border-border bg-panel-2 p-0.5" role="group" aria-label="View mode">
            {(
              [
                ["list", List, "List"],
                ["compact", Rows3, "Compact"],
                ["grid", LayoutGrid, "Grid"],
              ] as const
            ).map(([mode, Icon, label]) => (
              <button key={mode} type="button" title={label} aria-label={label} aria-pressed={view === mode} onClick={() => setView(mode)} className={cn("rounded-md p-1.5 transition", view === mode ? "bg-panel text-accent shadow-sm" : "text-muted hover:text-text")}>
                <Icon size={16} />
              </button>
            ))}
          </div>
          {!searching && (
            <>
              <Button icon={<FolderPlus size={16} />} title="New folder" onClick={() => void newFolder()}>
                <span className="hidden xl:inline">New folder</span>
              </Button>
              <Button variant="primary" icon={<Upload size={16} />} onClick={() => void actions.upload(path, "files")}>
                Upload
              </Button>
              <IconButton label="Upload a folder" icon={<FileUp size={18} />} onClick={() => void actions.upload(path, "folder")} />
              <IconButton label="More actions" icon={<MoreHorizontal size={18} />} onClick={(e) => openMenu(null, e.clientX, e.clientY)} />
            </>
          )}
        </div>

        {/* List */}
        <div className="relative flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border border-border bg-panel/40">
          {view !== "grid" && <ListHeader sort={sort} onSort={setSort} view={view} />}
          <div className="min-h-0 flex-1">
            <FileList
              items={items}
              view={view}
              selection={selection}
              privacy={!!d.settings?.privacyMode}
              loading={list.loading}
              error={list.error}
              offline={d.offline}
              onRetry={() => void list.reload()}
              isBusy={actions.isBusy}
              onOpen={openNode}
              onContext={openMenu}
              onMoveInto={(dest, paths) => void run(`${pluralFn(paths.length, "item")} moved`, () => ipc.driveMove(paths, dest))}
              emptyIcon={searching ? Search : undefined}
              emptyTitle={searching ? "No matching files" : "This folder is empty"}
              emptyDescription={searching ? "Try a different search or clear the filters." : "Drop files here, use Upload, or create a new folder."}
            />
          </div>
          {osDrag && (
            <div className="pointer-events-none absolute inset-0 z-20 flex items-center justify-center rounded-xl border-2 border-dashed border-accent-b bg-accent/10 text-sm font-medium text-accent backdrop-blur-[1px]">
              <Upload size={18} className="mr-2" /> Drop to upload into {path === "/" ? "My Drive" : path}
            </div>
          )}
        </div>
      </div>

      {details && (
        <aside className="ml-3 w-[300px] shrink-0 overflow-hidden rounded-xl border border-border bg-panel">
          <DetailsPanel
            key={details.path}
            node={details}
            busy={actions.isBusy(details.path)}
            privacyMode={!!d.settings?.privacyMode}
            restrictPreviews={!!d.settings?.restrictPreviews}
            encryptedCache={!!d.settings?.encryptedCache}
            protectNames={!!d.vault?.protectNames}
            onClose={() => {
              setPinned(null);
              selection.clear();
            }}
            onDownload={() => void actions.download([details])}
            onToggleFavorite={() => void run("", () => ipc.driveFavorite(details.path, !details.favorite))}
            onTogglePin={() => void run("", () => ipc.drivePinOffline(details.path, !details.offline))}
          />
        </aside>
      )}

      {menu && <ContextMenu x={menu.x} y={menu.y} items={menuItems} onClose={() => setMenu(null)} />}
      {confirmDialog}
      {promptDialog}
    </div>
  );
}
