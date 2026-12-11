import { useId, type ButtonHTMLAttributes, type InputHTMLAttributes, type ReactNode } from "react";

/** The standard loading mark: a small animated dither. Colour follows the text around it. */
export function Dither({ className = "size-4" }: { className?: string }) {
  return <span aria-hidden className={`dither-loader ${className}`} />;
}

/** A full-screen wait, used wherever a whole screen is loading. */
export function Loading({ label }: { label: string }) {
  return (
    <main role="status" aria-live="polite" className="grid min-h-dvh place-items-center px-4">
      <div className="flex flex-col items-center gap-5">
        <Dither className="size-14 text-ink [--px:3.5px]" />
        <p className="font-mono text-[13px] text-muted">
          {label}
          <span aria-hidden className="block-cursor ml-1.5" />
        </p>
      </div>
    </main>
  );
}

/** The journal mark: a ruled page with a spine and a ribbon, drawn on an 11px grid. */
export function Mark({ size = 22, inverted = false }: { size?: number; inverted?: boolean }) {
  const [ground, ink] = inverted ? ["var(--color-paper)", "var(--color-ink)"] : ["var(--color-ink)", "var(--color-paper)"];
  return (
    <svg width={size} height={size} viewBox="0 0 11 11" aria-hidden shapeRendering="crispEdges" className="flex-none">
      <path d="M0 0h11v11H0z" fill={ground} />
      <path d="M2 1h1v9H2zM4 2h5v1H4zM4 4h5v1H4zM4 6h3v1H4zM6 8h1v3H6z" fill={ink} />
    </svg>
  );
}

/** `tagClass` lets a narrow place hide the word "journal". */
export function Logo({ tagClass = "", inverted = false }: { tagClass?: string; inverted?: boolean }) {
  return (
    <span className="flex min-w-0 items-center gap-2.5">
      <Mark inverted={inverted} />
      <span className="text-[15px] font-semibold tracking-tight">
        prefill<span className={tagClass}> journal</span>
      </span>
    </span>
  );
}

type FieldProps = InputHTMLAttributes<HTMLInputElement> & { label: string; hint?: ReactNode };

export function Field({ label, hint, className = "", ...input }: FieldProps) {
  const id = useId();
  return (
    <div className={className}>
      <label htmlFor={id} className="mb-1.5 block text-[13px] font-medium">
        {label}
      </label>
      {/* 1px border drawn as a notched wrapper: it turns black on focus. */}
      <div className="notch bg-hair p-[1px] transition-colors duration-100 focus-within:bg-ink">
        <input
          id={id}
          aria-describedby={hint ? `${id}-hint` : undefined}
          {...input}
          className="notch h-11 w-full bg-paper px-4 text-[15px] outline-none placeholder:text-muted/70 disabled:opacity-60"
        />
      </div>
      {hint && (
        <p id={`${id}-hint`} className="mt-1.5 text-[12.5px] leading-[1.5] text-muted">
          {hint}
        </p>
      )}
    </div>
  );
}

export function Button({
  children,
  className = "",
  variant = "solid",
  busy = false,
  disabled,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: "solid" | "plain"; busy?: boolean }) {
  const look = variant === "solid" ? "bg-ink text-paper" : "bg-paper text-ink";
  return (
    <span className={`px-btn ${className}`}>
      <button
        {...rest}
        disabled={disabled || busy}
        aria-busy={busy || undefined}
        className={`notch relative h-11 w-full whitespace-nowrap px-5 text-[14px] font-medium disabled:cursor-not-allowed ${busy ? "cursor-progress" : "disabled:opacity-50"} ${look}`}
      >
        {busy && <span aria-hidden className="dither-loader absolute inset-0 opacity-[0.16]" />}
        <span className="relative inline-flex items-center justify-center gap-2.5">
          {busy && <span aria-hidden className="dither-loader size-3.5" />}
          {children}
        </span>
      </button>
    </span>
  );
}

/** Outlined card with notched corners. */
export function Card({ children, className = "" }: { children: ReactNode; className?: string }) {
  return (
    <div className={`notch bg-ink p-[1px] ${className}`}>
      <div className="notch bg-paper">{children}</div>
    </div>
  );
}

export function FormError({ children }: { children: ReactNode }) {
  return (
    <p role="alert" className="border-l-2 border-ink py-0.5 pl-3 text-[13.5px] leading-[1.5]">
      {children}
    </p>
  );
}

/** A closed journal with a strap and a clasp, drawn in pixels: the picture beside the signed-out screens. */
function ClosedJournal() {
  return (
    <div role="img" aria-label="A closed journal with a strap and a clasp" className="relative h-[330px] w-[240px] border border-paper bg-paper bg-[repeating-linear-gradient(0deg,rgb(11_11_11/.5)_0_1px,transparent_1px_3px),repeating-linear-gradient(90deg,rgb(11_11_11/.5)_0_1px,transparent_1px_3px)] shadow-[3px_3px_0_var(--color-ink),4px_4px_0_var(--color-paper),7px_7px_0_var(--color-ink),8px_8px_0_var(--color-paper)]">
      <span className="absolute inset-y-0 left-0 w-[18px] bg-ink" />
      <span className="absolute top-[140px] -right-3 h-[46px] w-[72px] border border-paper bg-ink" />
      <span className="absolute top-[152px] right-[14px] h-[22px] w-5 border-2 border-ink bg-paper" />
      <span className="absolute top-[159px] right-[21px] h-2 w-1.5 bg-ink" />
    </div>
  );
}

/** "1 Sign in · 2 Unlock": where the person is in getting to their journals. */
function Steps({ at }: { at: 1 | 2 }) {
  const step = (n: 1 | 2, label: string) => (
    <span className="flex items-center gap-2.5 text-[13px]" aria-current={n === at ? "step" : undefined}>
      <b className={`inline-flex size-[22px] items-center justify-center border border-ink font-mono text-[12px] font-medium ${n === at ? "bg-ink text-paper" : ""}`}>{n}</b>
      {label}
    </span>
  );
  return (
    <div className="mb-6 flex gap-[18px]" aria-label="Steps">
      {step(1, "Sign in")}
      {step(2, "Unlock")}
    </div>
  );
}

/**
 * The signed-out screens: a dark panel with a closed journal on the left (wide screens only), and
 * the form on paper to the right. `step` shows the sign in / unlock steps above the title.
 */
export function AuthPage({ title, subtitle, children, footer, step }: { title: string; subtitle?: ReactNode; children: ReactNode; footer?: ReactNode; step?: 1 | 2 }) {
  return (
    <div className="flex min-h-dvh">
      <section aria-label="prefill journal" className="relative hidden flex-1 flex-col justify-between overflow-hidden bg-ink px-14 py-11 text-paper lg:flex">
        <div aria-hidden className="absolute inset-0 bg-[radial-gradient(var(--color-paper)_1.2px,transparent_1.5px)] bg-[length:5px_5px] opacity-[0.16]" />
        <div className="relative">
          <Logo inverted />
        </div>
        <div className="relative flex justify-center">
          <ClosedJournal />
        </div>
        <div className="relative max-w-[420px]">
          <p className="text-[24px] leading-[1.3] font-semibold tracking-[-0.015em]">Your journals, locked with a key only you hold.</p>
          <p className="mt-2.5 text-[14px] leading-[1.55] text-paper/75">Every page and photo is encrypted on this device before it is synced. Open source, and you can run your own server.</p>
        </div>
      </section>
      <main className="flex w-full flex-none flex-col justify-center px-6 py-12 sm:px-16 lg:w-[560px]">
        <div className="enter mx-auto w-full max-w-[432px] [--enter-y:8px]">
          <div className="mb-10 lg:hidden">
            <Logo />
          </div>
          {step && <Steps at={step} />}
          <h1 className="text-[26px] font-semibold tracking-[-0.02em]">{title}</h1>
          {subtitle && <p className="mt-2 text-[14px] leading-[1.5] text-muted">{subtitle}</p>}
          <div className="mt-7">{children}</div>
          {footer && <p className="mt-7 text-[13.5px] text-muted">{footer}</p>}
        </div>
      </main>
    </div>
  );
}

/** The design's small notched button, used in toolbars and headers. */
export function ToolButton({ primary = false, className = "", ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { primary?: boolean }) {
  const look = primary ? "bg-ink text-paper" : "bg-paper text-ink hover:bg-side";
  return (
    <button
      {...rest}
      className={`notch-sm inline-flex h-9 items-center justify-center gap-2 border border-ink px-3.5 text-[13.5px] font-medium whitespace-nowrap disabled:cursor-not-allowed disabled:opacity-50 ${look} ${className}`}
    />
  );
}

export const Kbd = ({ children }: { children: ReactNode }) => <span className="kbd">{children}</span>;
