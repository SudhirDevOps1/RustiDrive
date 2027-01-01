import { useCallback, useState } from "react";
import { CloudOff, Clock, FolderOpen, Star, Users } from "lucide-react";
import { useAppData } from "../hooks/useAppData";
import { useAsync } from "../hooks/useAsync";
import { useExplorerHotkeys } from "../hooks/useExplorerHotkeys";
import { useNodeActions } from "../hooks/useNodeActions";
import { useSelection } from "../hooks/useSelection";
import { ipc } from "../lib/ipc";
import { goToFolder } from "../lib/utils";
import { plural } from "../lib/format";
import type { NodeDto } from "../lib/types";
import { Button } from "../components/Button";
import { useConfirm } from "../components/Modal";
import { DetailsPanel } from "../components/explorer/DetailsPanel";
import { FileList, sortNodes, type SortState } from "../components/explorer/FileList";
import type { ViewMode } from "../components/explorer/FileTile";
import { SelectionBar } from "../components/explorer/SelectionBar";
import { EmptyState, PageHeader } from "../components/Card";

interface CollectionProps {
  title: string;
  description: string;
  icon: typeof Clock;
  load: () => Promise<NodeDto[]>;
  emptyTitle: string;
  emptyDescription: string;
}

/** Recent / Favorites / Offline: one flat list with download, favorite, pin, delete and details. */
function CollectionPage({ title, description, icon, load, emptyTitle, emptyDescription }: CollectionProps) {
  const d = useAppData();
  const list = useAsync(load, [d.locked]);
  const [sort] = useState<SortState>({ field: "modified", dir: "desc" });
  const [view] = useState<ViewMode>("list");
  const [pinned, setPinned] = useState<NodeDto | null>(null);
  const items = sortNodes(list.data ?? [], sort);
  const selection = useSelection<NodeDto>(items);
  const actions = useNodeActions(list.reload);
  const { dialog, confirm } = useConfirm();

  const single = selection.items.length === 1 ? selection.items[0] : null;
  const details = pinned ?? single;

  const open = (node: NodeDto) => setPinned(node);

  const remove = async () => {
    const nodes = selection.items;
    if (nodes.length === 0) return;
    const ok = await confirm({
      title: `Delete ${plural(nodes.length, "item")}?`,
      message: "The selected items are moved to trash. You can undo this from the notification that follows.",
      confirmLabel: "Delete",
    });
    if (!ok) return;
    setPinned(null);
    selection.clear();
    await actions.remove(nodes);
  };

  const toggleFavorite = useCallback(async () => {
    const value = !selection.items.every((n) => n.favorite);
    for (const n of selection.items) await actions.setFavorite(n, value);
  }, [selection.items, actions]);

  const togglePin = useCallback(async () => {
    const value = !selection.items.every((n) => n.offline);
    for (const n of selection.items) await actions.setPinned(n, value);
  }, [selection.items, actions]);

  useExplorerHotkeys({
    enabled: true,
    selection,
    onDelete: () => void remove(),
    onRename: () => undefined,
    onOpen: () => single && open(single),
    onEscape: () => {
      selection.clear();
      setPinned(null);
    },
  });

  return (
    <div className="flex h-full">
      <div className="flex min-w-0 flex-1 flex-col">
        <PageHeader
          title={title}
          description={description}
          actions={
            <>
              <Button variant="primary" onClick={() => void actions.download(selection.items)} disabled={selection.items.length === 0}>
                Download
              </Button>
            </>
          }
        />
        {selection.items.length > 0 && (
          <div className="pb-3">
            <SelectionBar
              nodes={selection.items}
              clipboardCount={0}
              allowStructure={false}
              busy={selection.items.some((n) => actions.isBusy(n.path))}
              onClear={() => {
                selection.clear();
                setPinned(null);
              }}
              onCut={() => undefined}
              onCopy={() => undefined}
              onPaste={() => undefined}
              onRename={() => undefined}
              onDelete={() => void remove()}
              onDownload={() => void actions.download(selection.items)}
              onFavorite={() => void toggleFavorite()}
              onPin={() => void togglePin()}
              onProperties={() => single && setPinned(single)}
            />
          </div>
        )}
        <div className="min-h-0 flex-1 overflow-hidden rounded-xl border border-border bg-panel/40">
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
            onOpen={open}
            onContext={(node, x, y) => {
              if (node) selection.only(node.id);
            }}
            emptyIcon={icon}
            emptyTitle={emptyTitle}
            emptyDescription={emptyDescription}
          />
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
            onToggleFavorite={() => actions.setFavorite(details, !details.favorite)}
            onTogglePin={() => actions.setPinned(details, !details.offline)}
          />
        </aside>
      )}
      {dialog}
    </div>
  );
}

export function RecentPage() {
  return (
    <CollectionPage
      title="Recent"
      description="Files changed or opened recently across the drive."
      icon={Clock}
      load={ipc.driveRecent}
      emptyTitle="No recent files yet"
      emptyDescription="Files appear here as you work with the drive."
    />
  );
}

export function FavoritesPage() {
  return (
    <CollectionPage
      title="Favorites"
      description="Files and folders you marked as favorites."
      icon={Star}
      load={ipc.driveFavorites}
      emptyTitle="No favorites yet"
      emptyDescription="Right-click a file and choose Add to favorites."
    />
  );
}

export function OfflinePage() {
  return (
    <CollectionPage
      title="Offline Files"
      description="Pinned files kept on this device so they are available without a connection."
      icon={CloudOff}
      load={ipc.driveOffline}
      emptyTitle="No offline files yet"
      emptyDescription="Pin a file to keep a local copy. Use the pin button in the selection bar."
    />
  );
}

/** Sharing links are not part of this release; the page says so instead of offering a dead action. */
export function SharedPage() {
  return (
    <div className="h-full">
      <PageHeader title="Shared" description="Links and sharing for your drive." />
      <EmptyState
        icon={Users}
        title="Sharing links are not available in this version"
        description="Files live in your private Telegram channel. Only devices signed in to that account can reach them; there is no public link yet."
        className="mt-10"
        action={
          <Button icon={<FolderOpen size={16} />} onClick={() => goToFolder("/")}>
            Open My Drive
          </Button>
        }
      />
    </div>
  );
}
