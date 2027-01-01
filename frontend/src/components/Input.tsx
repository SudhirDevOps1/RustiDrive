import { ChevronDown, Eye, EyeOff } from "lucide-react";
import { useState, type InputHTMLAttributes, type ReactNode, type SelectHTMLAttributes, type TextareaHTMLAttributes } from "react";
import { cn } from "../lib/utils";

export function Input({ icon, trailing, className, ...rest }: InputHTMLAttributes<HTMLInputElement> & { icon?: ReactNode; trailing?: ReactNode }) {
  return (
    <div className={cn("relative", className)}>
      {icon && <span className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-muted">{icon}</span>}
      <input className={cn("input-base", !!icon && "pl-9", !!trailing && "pr-16")} {...rest} />
      {trailing && <span className="absolute right-2 top-1/2 -translate-y-1/2">{trailing}</span>}
    </div>
  );
}

/** Password input with a show/hide toggle. */
export function PasswordInput({ className, ...rest }: InputHTMLAttributes<HTMLInputElement>) {
  const [show, setShow] = useState(false);
  return (
    <div className={cn("relative", className)}>
      <input className="input-base pr-10" type={show ? "text" : "password"} autoComplete="current-password" {...rest} />
      <button
        type="button"
        onClick={() => setShow((s) => !s)}
        aria-label={show ? "Hide password" : "Show password"}
        title={show ? "Hide password" : "Show password"}
        className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-1 text-muted transition hover:text-text"
      >
        {show ? <EyeOff size={16} /> : <Eye size={16} />}
      </button>
    </div>
  );
}

export function Select({ className, children, ...rest }: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <div className={cn("relative", className)}>
      <select className="input-base appearance-none pr-8" {...rest}>
        {children}
      </select>
      <ChevronDown size={16} className="pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2 text-muted" />
    </div>
  );
}

export function Textarea({ className, ...rest }: TextareaHTMLAttributes<HTMLTextAreaElement>) {
  return <textarea className={cn("input-base min-h-[88px] resize-y py-2 font-mono text-xs leading-relaxed", className)} {...rest} />;
}

export function Field({ label, hint, error, children, htmlFor }: { label: string; hint?: string; error?: string; children: ReactNode; htmlFor?: string }) {
  return (
    <div className="space-y-1.5">
      <label htmlFor={htmlFor} className="block text-sm font-medium text-text">
        {label}
      </label>
      {children}
      {error ? <p className="text-xs text-danger">{error}</p> : hint ? <p className="text-xs text-muted">{hint}</p> : null}
    </div>
  );
}

/** Number input with an optional unit suffix. `value` is parsed defensively. */
export function NumberField({
  value,
  onChange,
  unit,
  min,
  max,
  step,
  disabled,
  className,
  ariaLabel,
}: {
  value: number;
  onChange: (value: number) => void;
  unit?: string;
  min?: number;
  max?: number;
  step?: number;
  disabled?: boolean;
  className?: string;
  ariaLabel: string;
}) {
  return (
    <div className={cn("relative w-36", className)}>
      <input
        type="number"
        aria-label={ariaLabel}
        className={cn("input-base tnum", unit && "pr-14")}
        value={Number.isFinite(value) ? value : 0}
        min={min}
        max={max}
        step={step}
        disabled={disabled}
        onChange={(e) => {
          const n = Number(e.target.value);
          onChange(Number.isFinite(n) ? n : 0);
        }}
      />
      {unit && <span className="pointer-events-none absolute right-3 top-1/2 -translate-y-1/2 text-xs text-muted">{unit}</span>}
    </div>
  );
}

export function Toggle({ checked, onChange, label, disabled }: { checked: boolean; onChange: (value: boolean) => void; label: string; disabled?: boolean }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      title={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={cn(
        "relative h-5 w-9 shrink-0 rounded-full border transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-b/70 focus-visible:ring-offset-2 focus-visible:ring-offset-panel",
        checked ? "border-transparent bg-gradient-to-r from-accent to-accent-b" : "border-border bg-panel-2",
        disabled && "cursor-not-allowed opacity-50",
      )}
    >
      <span className={cn("absolute top-[2px] h-3.5 w-3.5 rounded-full bg-white shadow transition-all duration-150", checked ? "left-[20px]" : "left-[2px]")} />
    </button>
  );
}

export function Kbd({ children }: { children: ReactNode }) {
  return (
    <kbd className="rounded border border-border bg-panel-2 px-1.5 py-0.5 font-sans text-2xs font-medium text-muted">{children}</kbd>
  );
}
