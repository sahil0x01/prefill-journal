import type { CSSProperties, ReactNode } from "react";
import type { Journal } from "./types";

/** A closed journal as an object: cover, spine, optional elastic band, name plate and ribbon. */
export function Book({
  journal,
  width,
  height,
  sub,
  large = false,
  label,
  onClick,
}: {
  journal: Pick<Journal, "name" | "cover" | "band" | "ribbon">;
  width: number;
  height: number;
  sub: ReactNode;
  large?: boolean;
  label: string;
  onClick?: () => void;
}) {
  const style: CSSProperties = { width, height };
  const parts = (
    <>
      <span className="spine" aria-hidden />
      {journal.band && <span className="band" aria-hidden />}
      <span className="plate">
        <span className="block">{journal.name || "Untitled"}</span>
        <span className="mt-[3px] block font-mono text-[11px] font-normal text-muted">{sub}</span>
      </span>
      {journal.ribbon && <span className="ribbon" aria-hidden />}
    </>
  );
  const cls = `book cover-${journal.cover} ${large ? "large thick" : ""} shrink-0`;
  return onClick ? (
    <button type="button" className={cls} style={style} aria-label={label} onClick={onClick}>
      {parts}
    </button>
  ) : (
    <div className={cls} style={style} role="img" aria-label={label}>
      {parts}
    </div>
  );
}
