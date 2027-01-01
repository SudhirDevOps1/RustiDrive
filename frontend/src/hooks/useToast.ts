import { useSyncExternalStore } from "react";

export type ToastKind = "info" | "success" | "warning" | "error";

export interface ToastAction {
  label: string;
  run: () => void;
}

export interface ToastItem {
  id: number;
  kind: ToastKind;
  title: string;
  message?: string;
  at: number;
  action?: ToastAction;
  ttl: number;
}

export interface ToastState {
  /** Currently visible toasts. */
  active: ToastItem[];
  /** Latest toasts, newest first (shown by the notification bell). */
  recent: ToastItem[];
}

let state: ToastState = { active: [], recent: [] };
const subscribers = new Set<() => void>();
let seq = 0;

function emit(): void {
  for (const s of subscribers) s();
}

const TTL: Record<ToastKind, number> = { info: 4500, success: 4500, warning: 7000, error: 8000 };

export const toastStore = {
  subscribe(fn: () => void): () => void {
    subscribers.add(fn);
    return () => {
      subscribers.delete(fn);
    };
  },
  getSnapshot(): ToastState {
    return state;
  },
  push(kind: ToastKind, title: string, message?: string, action?: ToastAction): number {
    const item: ToastItem = { id: ++seq, kind, title, message, at: Date.now(), action, ttl: action ? 9000 : TTL[kind] };
    state = { active: [...state.active.slice(-4), item], recent: [item, ...state.recent].slice(0, 30) };
    emit();
    return item.id;
  },
  dismiss(id: number): void {
    state = { ...state, active: state.active.filter((t) => t.id !== id) };
    emit();
  },
  clearRecent(): void {
    state = { ...state, recent: [] };
    emit();
  },
};

/** Fire-and-forget notification. `action` renders as a button on the toast. */
export function toast(kind: ToastKind, title: string, message?: string, action?: ToastAction): number {
  return toastStore.push(kind, title, message, action);
}

export function useToastState(): ToastState {
  return useSyncExternalStore(toastStore.subscribe, toastStore.getSnapshot);
}
