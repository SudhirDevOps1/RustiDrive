import { createContext, useContext, useEffect, useMemo, useRef, useState } from "react";
import { useEvent } from "./useEvent";
import { ipc } from "../lib/ipc";
import type { TransferRecord } from "../lib/types";

export interface TransferFeed {
  items: TransferRecord[];
  /** Smoothed bytes/second for one transfer (0 when not active). */
  speedOf: (id: string) => number;
  upBps: number;
  downBps: number;
  activeCount: number;
  queuedCount: number;
  doneCount: number;
  failedCount: number;
}

const EMPTY: TransferFeed = {
  items: [],
  speedOf: () => 0,
  upBps: 0,
  downBps: 0,
  activeCount: 0,
  queuedCount: 0,
  doneCount: 0,
  failedCount: 0,
};

export const TransfersContext = createContext<TransferFeed>(EMPTY);

export function useTransfers(): TransferFeed {
  return useContext(TransfersContext);
}

/**
 * Live transfer feed: seeded from `transfers_list`, then kept current through the
 * "transfers://update" event. Speeds are derived from consecutive byte snapshots.
 */
export function useTransferFeed(): TransferFeed {
  const [items, setItems] = useState<TransferRecord[]>([]);
  const [speeds, setSpeeds] = useState<Map<string, number>>(() => new Map());
  const speedsRef = useRef(speeds);
  speedsRef.current = speeds;
  const prev = useRef(new Map<string, { bytes: number; t: number }>());

  const apply = (next: TransferRecord[]) => {
    const now = Date.now();
    const known = new Set<string>();
    const computed = new Map<string, number>();
    for (const t of next) {
      known.add(t.id);
      const p = prev.current.get(t.id);
      let speed = speedsRef.current.get(t.id) ?? 0;
      if (t.state === "active" && p && now > p.t && t.bytesDone >= p.bytes) {
        const instant = ((t.bytesDone - p.bytes) * 1000) / (now - p.t);
        speed = speed > 0 ? speed * 0.5 + instant * 0.5 : instant;
      } else if (t.state !== "active") {
        speed = 0;
      }
      computed.set(t.id, speed);
      prev.current.set(t.id, { bytes: t.bytesDone, t: now });
    }
    for (const id of Array.from(prev.current.keys())) if (!known.has(id)) prev.current.delete(id);
    setSpeeds(computed);
    setItems(next);
  };

  useEvent<TransferRecord[]>("transfers://update", apply);

  useEffect(() => {
    let alive = true;
    ipc.transfersList().then(
      (list) => {
        if (alive && list) apply(list);
      },
      () => undefined,
    );
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return useMemo<TransferFeed>(() => {
    let upBps = 0;
    let downBps = 0;
    let activeCount = 0;
    let queuedCount = 0;
    let doneCount = 0;
    let failedCount = 0;
    for (const t of items) {
      const speed = speeds.get(t.id) ?? 0;
      if (t.state === "active") {
        activeCount += 1;
        if (t.kind === "upload") upBps += speed;
        else downBps += speed;
      } else if (t.state === "queued") queuedCount += 1;
      else if (t.state === "done") doneCount += 1;
      else if (t.state === "failed") failedCount += 1;
    }
    return { items, speedOf: (id: string) => speeds.get(id) ?? 0, upBps, downBps, activeCount, queuedCount, doneCount, failedCount };
  }, [items, speeds]);
}
