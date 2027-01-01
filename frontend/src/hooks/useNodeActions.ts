import { useCallback, useState } from "react";
import { useAppData } from "./useAppData";
import { toast } from "./useToast";
import { ipc } from "../lib/ipc";
import { pickFiles, pickFolder } from "../lib/dialogs";
import { plural } from "../lib/format";
import { errMsg, navigate } from "../lib/utils";
import type { NodeDto } from "../lib/types";

export interface NodeActions {
  /** Paths with an operation in flight (for per-row busy feedback). */
  busy: Set<string>;
  isBusy: (path: string) => boolean;
  /** Marks one node favorite / not favorite. */
  setFavorite: (node: NodeDto, favorite: boolean) => Promise<boolean>;
  /** Pins or unpins one node for offline use. */
  setPinned: (node: NodeDto, pinned: boolean) => Promise<boolean>;
  /** Asks for a destination folder, then queues one download per node into it. */
  download: (nodes: NodeDto[]) => Promise<void>;
  /** Deletes the nodes (confirmation is the caller's job); offers Undo via drive_restore. */
  remove: (nodes: NodeDto[]) => Promise<boolean>;
  /** Opens a file/folder picker and queues the selection for upload into `destDir`. */
  upload: (destDir: string, kind: "files" | "folder") => Promise<void>;
}

/** File actions shared by My Drive and the collection pages (Recent, Favorites, Offline). */
export function useNodeActions(refresh: () => Promise<unknown>): NodeActions {
  const { locked } = useAppData();
  const [busy, setBusy] = useState<Set<string>>(() => new Set());

  const withBusy = useCallback(async (paths: string[], run: () => Promise<void>): Promise<boolean> => {
    if (locked) {
      toast("warning", "Vault is locked", "Unlock the vault to continue.");
      return false;
    }
    setBusy((prev) => new Set([...prev, ...paths]));
    try {
      await run();
      return true;
    } catch (e) {
      toast("error", "Operation failed", errMsg(e));
      return false;
    } finally {
      setBusy((prev) => {
        const next = new Set(prev);
        for (const p of paths) next.delete(p);
        return next;
      });
    }
  }, [locked]);

  const setFavorite = useCallback(
    (node: NodeDto, favorite: boolean) =>
      withBusy([node.path], async () => {
        await ipc.driveFavorite(node.path, favorite);
        toast("success", favorite ? "Added to favorites" : "Removed from favorites", node.name);
        await refresh();
      }),
    [withBusy, refresh],
  );

  const setPinned = useCallback(
    (node: NodeDto, pinned: boolean) =>
      withBusy([node.path], async () => {
        await ipc.drivePinOffline(node.path, pinned);
        toast("success", pinned ? "Pinned for offline use" : "Offline pin removed", node.name);
        await refresh();
      }),
    [withBusy, refresh],
  );

  const download = useCallback(
    async (nodes: NodeDto[]): Promise<void> => {
      if (nodes.length === 0 || locked) {
        if (locked) toast("warning", "Vault is locked", "Unlock the vault to continue.");
        return;
      }
      const paths = nodes.map((n) => n.path);
      // The backend treats `dest` as a folder and picks a unique file name inside it.
      const dir = await pickFolder("Choose a download folder");
      if (dir === null) return;
      const targets = nodes.map((node) => ({ node, dest: dir }));
      await withBusy(paths, async () => {
        for (const t of targets) await ipc.transferDownload(t.node.path, t.dest);
        toast(
          "success",
          `${plural(targets.length, "download")} queued`,
          undefined,
          { label: "View transfers", run: () => navigate("transfers") },
        );
      });
    },
    [locked, withBusy],
  );

  const remove = useCallback(
    (nodes: NodeDto[]) =>
      withBusy(
        nodes.map((n) => n.path),
        async () => {
          const ids = await ipc.driveDelete(nodes.map((n) => n.path));
          toast("success", `${plural(nodes.length, "item")} moved to trash`, undefined, {
            label: "Undo",
            run: () => {
              ipc.driveRestore(ids)
                .then(() => refresh())
                .then(() => toast("success", "Deletion undone"))
                .catch((e: unknown) => toast("error", "Could not restore", errMsg(e)));
            },
          });
          await refresh();
        },
      ),
    [withBusy, refresh],
  );

  const upload = useCallback(
    async (destDir: string, kind: "files" | "folder"): Promise<void> => {
      if (locked) {
        toast("warning", "Vault is locked", "Unlock the vault to continue.");
        return;
      }
      const picked = kind === "folder" ? await pickFolder("Choose a folder to upload") : await pickFiles("Choose files to upload");
      if (picked === null || picked.length === 0) return;
      const paths = kind === "folder" ? [picked as string] : (picked as string[]);
      try {
        await ipc.transferUpload(paths, destDir, true);
        toast(
          "success",
          `${plural(paths.length, kind === "folder" ? "folder" : "file")} queued for upload`,
          destDir === "/" ? "Uploading to My Drive" : `Uploading to ${destDir}`,
          { label: "View transfers", run: () => navigate("transfers") },
        );
      } catch (e) {
        toast("error", "Upload could not be queued", errMsg(e));
      }
    },
    [locked],
  );

  const isBusy = useCallback((path: string) => busy.has(path), [busy]);

  return { busy, isBusy, setFavorite, setPinned, download, remove, upload };
}
