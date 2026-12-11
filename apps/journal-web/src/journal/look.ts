import type { Cover, Journal, Page, PageCount, Paper, Size } from "./types";

/** Labels and on-screen sizes. Kept apart from the store so it can be tested on its own. */

export const COVER_LABEL: Record<Cover, string> = { leather: "Leather", cloth: "Cloth", kraft: "Kraft", check: "Check", stripe: "Stripe" };
export const PAPER_LABEL: Record<Paper, string> = { lined: "Lined", dots: "Dot grid", grid: "Grid", blank: "Blank" };
export const SIZE_LABEL: Record<Size, string> = { pocket: "Pocket", a5: "A5", square: "Square" };

/** Width and height in CSS pixels: on the desk, and in the larger preview while making one. */
export const DESK_SIZE: Record<Size, [number, number]> = { pocket: [132, 192], a5: [168, 236], square: [176, 176] };
export const PREVIEW_SIZE: Record<Size, [number, number]> = { pocket: [180, 270], a5: [240, 340], square: [290, 290] };

export const countLabel = (n: PageCount) => (n ? `${n} pages` : "Endless");

/** The small line under the name plate on the desk, e.g. "Vol. 2 · A5 · lined" or "Square · Endless". */
export function plateLine(j: Pick<Journal, "volume" | "size" | "paper" | "pages">): string {
  return [j.volume > 1 ? `Vol. ${j.volume}` : "", SIZE_LABEL[j.size], j.pages ? PAPER_LABEL[j.paper].toLowerCase() : "Endless"].filter(Boolean).join(" · ");
}

export function countHint(n: PageCount): string {
  if (!n) return "Never fills up. You lose the feeling of a finished volume, so it is not the default.";
  return `About ${Math.round(n / 30)} months at a page a day. When it fills up it moves to the shelf and Volume 2 starts with the same cover.`;
}

// ── dates. A page belongs to the local calendar day it was written for.

const pad = (n: number) => String(n).padStart(2, "0");
export const localDay = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
export const dayToDate = (day: string) => {
  const [y, m, d] = day.split("-").map(Number);
  return new Date(y, m - 1, d);
};

/** ISO 8601 week number: weeks start on Monday, and week 1 holds the year's first Thursday. */
export function isoWeek(d: Date): number {
  const t = new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()));
  const dow = t.getUTCDay() || 7;
  t.setUTCDate(t.getUTCDate() + 4 - dow);
  const yearStart = Date.UTC(t.getUTCFullYear(), 0, 1);
  return Math.ceil(((t.getTime() - yearStart) / 86400000 + 1) / 7);
}

const WEEKDAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/** "Friday · week 50" and "11 December". */
export function deskHeading(d: Date): { kicker: string; title: string } {
  return { kicker: `${WEEKDAYS[d.getDay()]} · week ${isoWeek(d)}`, title: `${d.getDate()} ${MONTHS[d.getMonth()]}` };
}

/** When a journal was last written in, said the short way: "today", "yesterday", "Mon", "Nov 30", "Nov 30, 2025". */
export function lastWritten(day: string | null, today: Date): string {
  if (!day) return "not started";
  const d = dayToDate(day);
  const base = new Date(today.getFullYear(), today.getMonth(), today.getDate());
  const ago = Math.round((base.getTime() - d.getTime()) / 86400000);
  if (ago === 0) return "today";
  if (ago === 1) return "yesterday";
  if (ago > 1 && ago < 7) return WEEKDAYS[d.getDay()].slice(0, 3);
  const short = `${MONTHS[d.getMonth()].slice(0, 3)} ${d.getDate()}`;
  return d.getFullYear() === today.getFullYear() ? short : `${short}, ${d.getFullYear()}`;
}

/** Pages written in one journal, and the latest day among them. A day counts once. */
export function usage(journal: string, pages: { data: Pick<Page, "journal" | "day"> }[]): { used: number; last: string | null } {
  const days = new Set<string>();
  for (const p of pages) if (p.data.journal === journal) days.add(p.data.day);
  const last = [...days].sort().at(-1) ?? null;
  return { used: days.size, last };
}

/** "86 of 192 pages", or "23 pages" for an Endless journal. */
export const usedLine = (used: number, total: PageCount) => (total ? `${used} of ${total} pages` : `${used} ${used === 1 ? "page" : "pages"}`);
export const fillPercent = (used: number, total: PageCount) => (total ? Math.min(100, Math.round((used / total) * 100)) : 100);
