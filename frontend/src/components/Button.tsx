import type { ButtonHTMLAttributes, ReactNode } from "react";
import { Loader2 } from "lucide-react";
import { cn } from "../lib/utils";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";
export type ButtonSize = "sm" | "md";

const VARIANTS: Record<ButtonVariant, string> = {
  primary:
    "bg-gradient-to-r from-accent to-accent-b text-white shadow-sm shadow-accent/30 hover:brightness-110 active:brightness-95 disabled:hover:brightness-100",
  secondary: "border border-border bg-panel-2 text-text hover:border-muted hover:bg-panel active:bg-panel-2",
  ghost: "text-muted hover:bg-panel-2 hover:text-text active:bg-panel",
  danger: "border border-danger/40 bg-danger/10 text-danger hover:bg-danger/20 active:bg-danger/15",
};

const SIZES: Record<ButtonSize, string> = {
  sm: "h-8 gap-1.5 rounded-lg px-2.5 text-sm",
  md: "h-9 gap-2 rounded-lg px-3.5 text-sm",
};

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  icon?: ReactNode;
  loading?: boolean;
}

export function Button({ variant = "secondary", size = "md", icon, loading, className, children, disabled, type, ...rest }: ButtonProps) {
  return (
    <button
      type={type ?? "button"}
      disabled={disabled || loading}
      className={cn(
        "inline-flex select-none items-center justify-center whitespace-nowrap font-medium transition duration-150",
        "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-b/70 focus-visible:ring-offset-2 focus-visible:ring-offset-bg",
        "disabled:cursor-not-allowed disabled:opacity-50",
        VARIANTS[variant],
        SIZES[size],
        className,
      )}
      {...rest}
    >
      {loading ? <Loader2 size={16} className="animate-spin" /> : icon}
      {children}
    </button>
  );
}

export interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  /** Accessible name; also shown as a native tooltip. */
  label: string;
  icon: ReactNode;
  variant?: ButtonVariant;
  size?: ButtonSize;
  active?: boolean;
  loading?: boolean;
}

export function IconButton({ label, icon, variant = "ghost", size = "sm", active, loading, className, disabled, type, ...rest }: IconButtonProps) {
  return (
    <Button
      type={type ?? "button"}
      variant={variant}
      size={size}
      title={label}
      aria-label={label}
      aria-pressed={active}
      loading={loading}
      disabled={disabled}
      className={cn("w-8 px-0 sm:w-8", size === "md" && "w-9", active && "bg-accent/15 text-accent hover:text-accent", className)}
      {...rest}
    >
      {icon}
    </Button>
  );
}
