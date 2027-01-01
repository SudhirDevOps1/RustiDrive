import { useEffect, useRef } from "react";
import { listen } from "@tauri-apps/api/event";

/** Subscribes to a Tauri event; the handler is always the latest closure. */
export function useEvent<T>(name: string, handler: (payload: T) => void): void {
  const ref = useRef(handler);
  ref.current = handler;

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    listen<T>(name, (event) => ref.current(event.payload))
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {
        // Not running inside Tauri (or the event plugin is unavailable): nothing to do.
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [name]);
}
