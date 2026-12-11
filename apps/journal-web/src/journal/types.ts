/** What goes inside an encrypted record. The server never sees any of this. */

export const COVERS = ["leather", "cloth", "kraft", "check", "stripe"] as const;
export const SIZES = ["pocket", "a5", "square"] as const;
export const PAPERS = ["lined", "dots", "grid", "blank"] as const;
/** Page budgets. 0 means Endless. */
export const PAGE_COUNTS = [96, 192, 240, 0] as const;

export type Cover = (typeof COVERS)[number];
export type Size = (typeof SIZES)[number];
export type Paper = (typeof PAPERS)[number];
export type PageCount = (typeof PAGE_COUNTS)[number];

export type Journal = {
  type: "journal";
  name: string;
  cover: Cover;
  size: Size;
  paper: Paper;
  /** How many pages it holds; 0 is Endless. */
  pages: PageCount;
  band: boolean;
  ribbon: boolean;
  /** Show a short question on a fresh page. */
  prompts: boolean;
  /** Photos keep their colour instead of the black-and-white default. */
  colour: boolean;
  /** 1 for the first book; Volume 2 continues the same journal when the first fills up. */
  volume: number;
  /** The id of Volume 1, shared by every volume of the same journal. Absent on Volume 1 itself. */
  series?: string;
  /** When it filled up and moved to the shelf. */
  shelved?: number;
  created: number;
};

/** One dated page. `day` is the local calendar date it belongs to, as YYYY-MM-DD. */
export type Page = {
  type: "page";
  journal: string;
  day: string;
  body: string;
  /** The pen the page is written with. Absent means the fountain pen. */
  pen?: Pen;
  created: number;
  updated: number;
};

export const PENS = ["fountain", "ballpoint", "typewriter", "pencil", "highlighter"] as const;
export type Pen = (typeof PENS)[number];

export type Content = Journal | Page;

/** A decrypted record plus the version the server last confirmed. */
export type Entry<T extends Content = Content> = { id: string; version: number; data: T };

export const isJournal = (e: Entry): e is Entry<Journal> => e.data.type === "journal";
export const isPage = (e: Entry): e is Entry<Page> => e.data.type === "page";

const DAY = /^\d{4}-\d{2}-\d{2}$/;

export function isContent(value: unknown): value is Content {
  const v = value as Content | null;
  if (!v || typeof v !== "object") return false;
  if (v.type === "journal")
    return (
      typeof v.name === "string" &&
      (COVERS as readonly string[]).includes(v.cover) &&
      (SIZES as readonly string[]).includes(v.size) &&
      (PAPERS as readonly string[]).includes(v.paper) &&
      (PAGE_COUNTS as readonly number[]).includes(v.pages)
    );
  if (v.type === "page")
    return (
      typeof v.journal === "string" &&
      typeof v.day === "string" &&
      DAY.test(v.day) &&
      typeof v.body === "string" &&
      (v.pen === undefined || (PENS as readonly string[]).includes(v.pen))
    );
  return false;
}
