import {
  forwardRef,
  useEffect,
  useId,
  useRef,
  useState,
  useSyncExternalStore,
  type ButtonHTMLAttributes,
  type InputHTMLAttributes,
  type ReactNode,
  type SelectHTMLAttributes,
  type TextareaHTMLAttributes,
} from "react";

function cx(...parts: Array<string | false | null | undefined>): string {
  return parts.filter(Boolean).join(" ");
}

export { cx };

// ---------------------------------------------------------------------------
// Icon (Codicons, the VS Code icon set)
// ---------------------------------------------------------------------------

export function Icon({ name, label, className }: { name: string; label?: string; className?: string }) {
  return (
    <i
      className={cx("codicon", `codicon-${name}`, className)}
      aria-hidden={label ? undefined : true}
      aria-label={label}
      role={label ? "img" : undefined}
    />
  );
}

// ---------------------------------------------------------------------------
// Button
// ---------------------------------------------------------------------------

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "primary" | "secondary" | "ghost" | "danger";
  size?: "sm" | "md" | "lg";
  icon?: string;
  /** Icon-only button; `aria-label` is then required. */
  iconOnly?: boolean;
  block?: boolean;
};

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { variant = "secondary", size = "md", icon, iconOnly, block, className, children, type = "button", ...rest },
  ref,
) {
  return (
    <button
      ref={ref}
      type={type}
      className={cx(
        "dk-button",
        `dk-button--${variant}`,
        size !== "md" && `dk-button--${size}`,
        iconOnly && "dk-button--icon",
        block && "dk-button--block",
        className,
      )}
      {...rest}
    >
      {icon && <Icon name={icon} />}
      {!iconOnly && children}
    </button>
  );
});

// ---------------------------------------------------------------------------
// Fields
// ---------------------------------------------------------------------------

type FieldShellProps = {
  label: ReactNode;
  hint?: ReactNode;
  error?: ReactNode;
  children: (ids: { inputId: string; describedBy: string | undefined }) => ReactNode;
};

function FieldShell({ label, hint, error, children }: FieldShellProps) {
  const inputId = useId();
  const hintId = useId();
  const errorId = useId();
  const describedBy = [hint ? hintId : null, error ? errorId : null].filter(Boolean).join(" ") || undefined;
  return (
    <div className="dk-field">
      <label className="dk-field__label" htmlFor={inputId}>
        {label}
      </label>
      {children({ inputId, describedBy })}
      {hint && !error && (
        <div id={hintId} className="dk-field__hint">
          {hint}
        </div>
      )}
      {error && (
        <div id={errorId} className="dk-field__error" role="alert">
          <Icon name="error" />
          <span>{error}</span>
        </div>
      )}
    </div>
  );
}

type TextFieldProps = Omit<InputHTMLAttributes<HTMLInputElement>, "id"> & {
  label: ReactNode;
  hint?: ReactNode;
  error?: ReactNode;
  mono?: boolean;
};

export const TextField = forwardRef<HTMLInputElement, TextFieldProps>(function TextField(
  { label, hint, error, mono, className, ...rest },
  ref,
) {
  return (
    <FieldShell label={label} hint={hint} error={error}>
      {({ inputId, describedBy }) => (
        <input
          ref={ref}
          id={inputId}
          aria-describedby={describedBy}
          aria-invalid={error ? true : undefined}
          className={cx("dk-input", mono && "dk-input--mono", className)}
          {...rest}
        />
      )}
    </FieldShell>
  );
});

type TextAreaFieldProps = Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, "id"> & {
  label: ReactNode;
  hint?: ReactNode;
  error?: ReactNode;
};

export function TextAreaField({ label, hint, error, className, ...rest }: TextAreaFieldProps) {
  return (
    <FieldShell label={label} hint={hint} error={error}>
      {({ inputId, describedBy }) => (
        <textarea
          id={inputId}
          aria-describedby={describedBy}
          aria-invalid={error ? true : undefined}
          className={cx("dk-input", className)}
          {...rest}
        />
      )}
    </FieldShell>
  );
}

type SelectFieldProps = Omit<SelectHTMLAttributes<HTMLSelectElement>, "id"> & {
  label: ReactNode;
  hint?: ReactNode;
  error?: ReactNode;
  options: ReadonlyArray<{ value: string; label: string }>;
};

export function SelectField({ label, hint, error, options, className, ...rest }: SelectFieldProps) {
  return (
    <FieldShell label={label} hint={hint} error={error}>
      {({ inputId, describedBy }) => (
        <select
          id={inputId}
          aria-describedby={describedBy}
          aria-invalid={error ? true : undefined}
          className={cx("dk-input dk-select", className)}
          {...rest}
        >
          {options.map((o) => (
            <option key={o.value} value={o.value}>
              {o.label}
            </option>
          ))}
        </select>
      )}
    </FieldShell>
  );
}

/** A checkbox with its label to the right and an optional line of help. */
export function Checkbox({
  label,
  hint,
  checked,
  onChange,
  disabled,
}: {
  label: ReactNode;
  hint?: ReactNode;
  checked: boolean;
  onChange(checked: boolean): void;
  disabled?: boolean;
}) {
  const id = useId();
  const hintId = useId();
  return (
    <div className="dk-check">
      <input
        id={id}
        type="checkbox"
        checked={checked}
        disabled={disabled}
        aria-describedby={hint ? hintId : undefined}
        onChange={(e) => onChange(e.target.checked)}
      />
      <div>
        <label htmlFor={id} className="dk-check__label">
          {label}
        </label>
        {hint && (
          <div id={hintId} className="dk-field__hint">
            {hint}
          </div>
        )}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Banner
// ---------------------------------------------------------------------------

const BANNER_ICONS = { info: "info", ok: "pass", warn: "warning", danger: "error" } as const;

export function Banner({
  tone = "info",
  title,
  children,
  actions,
  className,
}: {
  tone?: keyof typeof BANNER_ICONS;
  title?: ReactNode;
  children?: ReactNode;
  actions?: ReactNode;
  className?: string;
}) {
  return (
    <div className={cx("dk-banner", `dk-banner--${tone}`, className)} role={tone === "danger" ? "alert" : "status"}>
      <Icon name={BANNER_ICONS[tone]} />
      <div className="dk-banner__body">
        {title && <div className="dk-banner__title">{title}</div>}
        {children}
      </div>
      {actions}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Dialog: a thin wrapper over the native <dialog>, which handles focus
// trapping, Escape and the top layer for us.
// ---------------------------------------------------------------------------

export function Dialog({
  open,
  title,
  onClose,
  children,
  footer,
  dismissable = true,
  width,
}: {
  open: boolean;
  title: ReactNode;
  onClose: () => void;
  children: ReactNode;
  footer?: ReactNode;
  /** When false, Escape and the backdrop do not close the dialog. */
  dismissable?: boolean;
  width?: number;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (open && !el.open) el.showModal();
    if (!open && el.open) el.close();
  }, [open]);

  return (
    <dialog
      ref={ref}
      className="dk-dialog"
      aria-labelledby={titleId}
      style={width ? { width: `min(${width}px, calc(100vw - 48px))` } : undefined}
      onCancel={(e) => {
        e.preventDefault();
        if (dismissable) onClose();
      }}
      onClick={(e) => {
        if (dismissable && e.target === e.currentTarget) onClose();
      }}
    >
      {open && (
        <>
          <div className="dk-dialog__header">
            <h2 id={titleId} className="dk-dialog__title">
              {title}
            </h2>
            {dismissable && (
              <Button variant="ghost" size="sm" iconOnly icon="close" aria-label="Close" onClick={onClose} />
            )}
          </div>
          <div className="dk-dialog__body">{children}</div>
          {footer && <div className="dk-dialog__footer">{footer}</div>}
        </>
      )}
    </dialog>
  );
}

// ---------------------------------------------------------------------------
// Small pieces
// ---------------------------------------------------------------------------

export function Kbd({ children }: { children: ReactNode }) {
  return <kbd className="dk-kbd">{children}</kbd>;
}

export function Dot({ tone, label }: { tone: "ok" | "warn" | "danger" | "idle" | "accent"; label?: string }) {
  return <span className={cx("dk-dot", `dk-dot--${tone}`)} role={label ? "img" : undefined} aria-label={label} />;
}

export function Tag({
  tone,
  children,
  icon,
}: {
  tone?: "ok" | "warn" | "danger" | "accent";
  children: ReactNode;
  icon?: string;
}) {
  return (
    <span className={cx("dk-tag", tone && `dk-tag--${tone}`)}>
      {icon && <Icon name={icon} />}
      {children}
    </span>
  );
}

export function Progress({ label }: { label: string }) {
  return <div className="dk-progress" role="progressbar" aria-label={label} />;
}

// ---------------------------------------------------------------------------
// Theme
// ---------------------------------------------------------------------------

export type ThemePreference = "system" | "light" | "dark";
const THEME_KEY = "deskcheck.theme";

function systemTheme(): "light" | "dark" {
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

type Appearance = { theme: ThemePreference; resolved: "light" | "dark" };

/**
 * The theme lives in one store so every part of the app agrees. It is applied
 * to <html> as `data-theme`, and a `dk-appearance` event tells non-React code
 * (Monaco) to follow.
 */
const appearance = (() => {
  const stored = localStorage.getItem(THEME_KEY);
  const theme: ThemePreference = stored === "light" || stored === "dark" ? stored : "system";
  let state: Appearance = { theme, resolved: theme === "system" ? systemTheme() : theme };
  const listeners = new Set<() => void>();

  const apply = () => {
    document.documentElement.dataset.theme = state.resolved;
    window.dispatchEvent(new Event("dk-appearance"));
  };
  const set = (theme: ThemePreference) => {
    state = { theme, resolved: theme === "system" ? systemTheme() : theme };
    apply();
    for (const l of listeners) l();
  };
  window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => set(state.theme));
  apply();

  return {
    get: () => state,
    subscribe: (l: () => void) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    setTheme: (t: ThemePreference) => {
      localStorage.setItem(THEME_KEY, t);
      set(t);
    },
  };
})();

/** [preference, setPreference, the theme actually shown] */
export function useTheme(): [ThemePreference, (t: ThemePreference) => void, "light" | "dark"] {
  const a = useSyncExternalStore(appearance.subscribe, appearance.get);
  return [a.theme, appearance.setTheme, a.resolved];
}

// ---------------------------------------------------------------------------
// Menus, segmented controls, empty states, toasts
// ---------------------------------------------------------------------------

export type MenuItem =
  { label: string; icon?: string; hint?: string; danger?: boolean; disabled?: boolean; onSelect(): void } | "separator";

/** A button that opens a small menu. Closes on outside click and Escape. */
export function MenuButton({
  label,
  items,
  align = "right",
  icon = "ellipsis",
  children,
  variant = "ghost",
  size = "sm",
}: {
  /** Accessible name; also the visible text when `children` is absent and `icon` is null. */
  label: string;
  items: ReadonlyArray<MenuItem>;
  align?: "left" | "right";
  icon?: string | null;
  children?: ReactNode;
  variant?: ButtonProps["variant"];
  size?: ButtonProps["size"];
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  return (
    <div className="dk-menu-anchor" ref={ref}>
      <Button
        variant={variant}
        size={size}
        icon={icon ?? undefined}
        iconOnly={!children && icon !== null}
        aria-label={children ? undefined : label}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {children}
      </Button>
      {open && (
        <div
          className={cx("dk-menu", align === "right" ? "dk-menu--right" : "dk-menu--left")}
          role="menu"
          aria-label={label}
        >
          {items.map((item, i) =>
            item === "separator" ? (
              <div key={`sep-${i}`} className="dk-menu__sep" role="separator" />
            ) : (
              <button
                key={item.label}
                type="button"
                role="menuitem"
                disabled={item.disabled}
                className={cx("dk-menu__item", item.danger && "dk-menu__item--danger")}
                onClick={() => {
                  setOpen(false);
                  item.onSelect();
                }}
              >
                {item.icon && <Icon name={item.icon} />}
                <span>
                  <span className="dk-menu__label">{item.label}</span>
                  {item.hint && <span className="dk-menu__hint">{item.hint}</span>}
                </span>
              </button>
            ),
          )}
        </div>
      )}
    </div>
  );
}

export function Segmented<T extends string>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: T;
  options: ReadonlyArray<{ value: T; label: string; icon?: string }>;
  onChange(value: T): void;
}) {
  return (
    <div className="dk-seg" role="radiogroup" aria-label={label}>
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={o.value === value}
          className="dk-seg__item"
          onClick={() => onChange(o.value)}
        >
          {o.icon && <Icon name={o.icon} />}
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function EmptyState({
  icon,
  title,
  children,
  actions,
}: {
  icon: string;
  title: ReactNode;
  children?: ReactNode;
  actions?: ReactNode;
}) {
  return (
    <div className="dk-empty">
      <div className="dk-empty__icon">
        <Icon name={icon} />
      </div>
      <div className="dk-empty__title">{title}</div>
      {children && <div className="dk-empty__text">{children}</div>}
      {actions && <div className="dk-empty__actions">{actions}</div>}
    </div>
  );
}

type Toast = { id: number; message: ReactNode; tone: "ok" | "info" | "danger" };
const toasts = (() => {
  let list: Toast[] = [];
  let next = 1;
  const listeners = new Set<() => void>();
  const emit = () => listeners.forEach((l) => l());
  return {
    get: () => list,
    subscribe: (l: () => void) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    push(message: ReactNode, tone: Toast["tone"]) {
      const id = next++;
      list = [...list, { id, message, tone }];
      emit();
      window.setTimeout(
        () => {
          list = list.filter((t) => t.id !== id);
          emit();
        },
        tone === "danger" ? 8000 : 4000,
      );
    },
  };
})();

/** Show a short confirmation ("Exported", "Saved to …") in the corner. */
export function toast(message: ReactNode, tone: Toast["tone"] = "ok"): void {
  toasts.push(message, tone);
}

/** Render once near the root of the app. */
export function Toaster() {
  const list = useSyncExternalStore(toasts.subscribe, toasts.get);
  return (
    <div className="dk-toasts" role="status" aria-live="polite">
      {list.map((t) => (
        <div key={t.id} className={cx("dk-toast", `dk-toast--${t.tone}`)}>
          <Icon name={t.tone === "ok" ? "pass-filled" : t.tone === "danger" ? "error" : "info"} />
          <span>{t.message}</span>
        </div>
      ))}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Formatting helpers shared by both apps
// ---------------------------------------------------------------------------

/** "1:05:09", "12:03", "0:42". */
export function formatCountdown(ms: number): string {
  const total = Math.max(0, Math.ceil(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => n.toString().padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
}

/** "just now", "12 s ago", "3 min ago". */
export function formatAgo(ms: number): string {
  const s = Math.round(ms / 1000);
  if (s < 3) return "just now";
  if (s < 60) return `${s} s ago`;
  const m = Math.round(s / 60);
  if (m < 60) return `${m} min ago`;
  return `${Math.round(m / 60)} h ago`;
}

export function pluralize(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}
