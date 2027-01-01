import { useEffect, useRef } from "react";

export interface HotkeyContext {
  /** True when focus is in a text field / select / contenteditable. */
  typing: boolean;
  /** True when Ctrl (Windows/Linux) or Cmd (macOS) is held. */
  mod: boolean;
}

export type HotkeyHandler = (event: KeyboardEvent, ctx: HotkeyContext) => void;

/** Window-level keydown listener. Pages register their own shortcuts here. */
export function useHotkeys(handler: HotkeyHandler): void {
  const ref = useRef(handler);
  ref.current = handler;

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      const tag = target?.tagName ?? "";
      const typing = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || !!target?.isContentEditable;
      ref.current(event, { typing, mod: event.ctrlKey || event.metaKey });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}
