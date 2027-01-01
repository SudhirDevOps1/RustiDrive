import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { X } from "lucide-react";
import { cn } from "../lib/utils";
import { Button } from "./Button";
import { Field, Input } from "./Input";

interface ModalProps {
  open: boolean;
  onClose: () => void;
  title: string;
  description?: ReactNode;
  children?: ReactNode;
  footer?: ReactNode;
  width?: "sm" | "md" | "lg";
}

const WIDTHS = { sm: "max-w-sm", md: "max-w-md", lg: "max-w-2xl" };

export function Modal({ open, onClose, title, description, children, footer, width = "md" }: ModalProps) {
  const panel = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  // Move focus into the dialog so keyboard users land on the first control.
  useEffect(() => {
    if (!open) return;
    const el = panel.current;
    const first = el?.querySelector<HTMLElement>("input, select, textarea, button:not([data-close])");
    first?.focus();
  }, [open]);

  if (!open) return null;
  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center p-4">
      <div className="absolute inset-0 animate-fade-in bg-black/60 backdrop-blur-[2px]" onClick={onClose} />
      <div ref={panel} role="dialog" aria-modal="true" aria-label={title} className={cn("relative w-full animate-pop rounded-2xl border border-border bg-panel p-5 shadow-pop", WIDTHS[width])}>
        <div className="mb-4 flex items-start justify-between gap-4">
          <div className="min-w-0">
            <h2 className="text-lg font-semibold">{title}</h2>
            {description && <p className="mt-1 text-sm text-muted">{description}</p>}
          </div>
          <button
            type="button"
            data-close
            onClick={onClose}
            aria-label="Close"
            className="-mr-1 rounded-lg p-1 text-muted transition hover:bg-panel-2 hover:text-text"
          >
            <X size={18} />
          </button>
        </div>
        {children}
        {footer && <div className="mt-5 flex justify-end gap-2">{footer}</div>}
      </div>
    </div>
  );
}

// ------------------------------------------------------------ confirm / prompt

export interface ConfirmOptions {
  title: string;
  message: ReactNode;
  confirmLabel?: string;
  cancelLabel?: string;
  tone?: "danger" | "primary";
}

/** Imperative confirmation dialog for destructive actions. */
export function useConfirm(): { dialog: ReactNode; confirm: (options: ConfirmOptions) => Promise<boolean> } {
  const [state, setState] = useState<{ options: ConfirmOptions; resolve: (v: boolean) => void } | null>(null);
  const confirm = useCallback((options: ConfirmOptions) => new Promise<boolean>((resolve) => setState({ options, resolve })), []);
  const settle = (v: boolean) => {
    state?.resolve(v);
    setState(null);
  };
  const dialog = (
    <Modal open={state !== null} onClose={() => settle(false)} title={state?.options.title ?? ""} width="sm">
      <div className="text-sm leading-relaxed text-muted">{state?.options.message}</div>
      <div className="mt-5 flex justify-end gap-2">
        <Button onClick={() => settle(false)}>{state?.options.cancelLabel ?? "Cancel"}</Button>
        <Button variant={state?.options.tone === "primary" ? "primary" : "danger"} onClick={() => settle(true)} autoFocus>
          {state?.options.confirmLabel ?? "Confirm"}
        </Button>
      </div>
    </Modal>
  );
  return { dialog, confirm };
}

export interface PromptOptions {
  title: string;
  label: string;
  defaultValue?: string;
  placeholder?: string;
  confirmLabel?: string;
  validate?: (value: string) => string | null;
}

/** Imperative single-value input dialog (rename, new folder). */
export function usePrompt(): { dialog: ReactNode; prompt: (options: PromptOptions) => Promise<string | null> } {
  const [state, setState] = useState<{ options: PromptOptions; value: string; error: string | null } | null>(null);
  const resolver = useRef<((v: string | null) => void) | null>(null);

  const prompt = useCallback(
    (options: PromptOptions) =>
      new Promise<string | null>((resolve) => {
        resolver.current = resolve;
        setState({ options, value: options.defaultValue ?? "", error: null });
      }),
    [],
  );

  const settle = (value: string | null) => {
    resolver.current?.(value);
    resolver.current = null;
    setState(null);
  };

  const submit = () => {
    if (!state) return;
    const value = state.value.trim();
    const error = value.length === 0 ? "Enter a name" : (state.options.validate?.(value) ?? null);
    if (error) {
      setState({ ...state, error });
      return;
    }
    settle(value);
  };

  const dialog = (
    <Modal
      open={state !== null}
      onClose={() => settle(null)}
      title={state?.options.title ?? ""}
      width="sm"
      footer={
        <>
          <Button onClick={() => settle(null)}>Cancel</Button>
          <Button variant="primary" onClick={submit}>
            {state?.options.confirmLabel ?? "OK"}
          </Button>
        </>
      }
    >
      {state && (
        <Field label={state.options.label} error={state.error ?? undefined}>
          <Input
            autoFocus
            value={state.value}
            placeholder={state.options.placeholder}
            onChange={(e) => setState({ ...state, value: e.target.value, error: null })}
            onKeyDown={(e) => {
              if (e.key === "Enter") submit();
            }}
          />
        </Field>
      )}
    </Modal>
  );
  return { dialog, prompt };
}

/** Rejects names the drive cannot store. */
export function invalidName(name: string): string | null {
  if (name === "." || name === "..") return 'Use a name other than "." or ".."';
  if (/[\\/:*?"<>|]/.test(name) || name.includes("\0")) return 'Names cannot contain \\ / : * ? " < > |';
  if (name.trim().length !== name.length) return "Names cannot start or end with a space";
  return null;
}
