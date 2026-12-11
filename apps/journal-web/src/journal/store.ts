import { useCallback, useEffect, useReducer, useRef } from "react";
import { api, ApiError, errorMessage } from "../api";
import { vault } from "../crypto/client";
import { report } from "../report";
import { localDay } from "./look";
import { isContent, isJournal, isPage, type Content, type Entry, type Journal, type Page, type Pen } from "./types";

export type Status = "loading" | "ready" | "error";
/** `error` carries a message; `offline` means the write is waiting to retry. */
export type SaveState = { kind: "saved" } | { kind: "saving" } | { kind: "offline" } | { kind: "error"; message: string };

const SAVE_DELAY_MS = 600;
const RETRY_MS = 5000;
const POLL_MS = 15000;

/** What a new journal starts as; the form changes what the person picks. */
export const NEW_JOURNAL: Omit<Journal, "created"> = {
  type: "journal",
  name: "Daily",
  cover: "leather",
  size: "a5",
  paper: "lined",
  pages: 192,
  band: true,
  ribbon: true,
  prompts: false,
  colour: false,
  volume: 1,
};

/**
 * The journals and pages of one signed-in, unlocked account (the same sync as prefill Notes).
 *
 * - Everything is decrypted in the worker and held in memory only.
 * - Edits show immediately and are saved a moment later.
 * - Each write names the version it started from. If another device got there first, a
 *   journal's settings take this device's change on top of theirs, and a page keeps both:
 *   theirs stays and ours is saved as a second page for the same day, so nothing written is lost.
 * - A poll and focus/online events pull changes made on other devices.
 */
export function useJournals() {
  const [, bump] = useReducer((n: number) => n + 1, 0);
  const [state, setState] = useReducer(
    (s: { status: Status; save: SaveState; error: string | null }, patch: Partial<{ status: Status; save: SaveState; error: string | null }>) => ({ ...s, ...patch }),
    { status: "loading" as Status, save: { kind: "saved" } as SaveState, error: null },
  );

  const entries = useRef(new Map<string, Entry>());
  /** Edits not yet confirmed by the server, newest content per record. */
  const dirty = useRef(new Map<string, Content>());
  const timers = useRef(new Map<string, ReturnType<typeof setTimeout>>());
  const chains = useRef(new Map<string, Promise<void>>());
  const cursor = useRef(0);
  const reportedOpen = useRef(false);
  const touch = () => bump();

  /** Pull everything after the cursor. `force` applies the server's copy even over unsaved edits. */
  const pull = useCallback(async (force?: string) => {
    for (;;) {
      const page = await api.listRecords(cursor.current);
      const live = page.records.filter((r) => !r.deleted);
      const opened = await vault.openRecords(live.map((r) => ({ id: r.id, ciphertext: r.ciphertext })));
      const unreadable = opened.filter((d) => !isContent(d)).length;
      if (unreadable && !reportedOpen.current) {
        // Records that won't decrypt or parse: only the count is sent, never anything about them.
        reportedOpen.current = true;
        void report("sync", new Error("records did not open"), { count: String(unreadable) });
      }
      const byId = new Map(live.map((r, i) => [r.id, opened[i]]));
      for (const r of page.records) {
        const keepLocal = dirty.current.has(r.id) && r.id !== force;
        if (r.deleted) {
          if (keepLocal) continue;
          entries.current.delete(r.id);
          dirty.current.delete(r.id);
          continue;
        }
        const data = byId.get(r.id);
        if (!isContent(data) || keepLocal) continue;
        entries.current.set(r.id, { id: r.id, version: r.version, data });
        if (r.id === force) dirty.current.delete(r.id);
      }
      cursor.current = page.next;
      if (!page.more) break;
    }
    touch();
  }, []);

  // ── load, then keep in step with other devices
  useEffect(() => {
    let stopped = false;
    const sync = () => pull().catch(() => {});
    pull().then(
      () => !stopped && setState({ status: "ready" }),
      (e) => !stopped && setState({ status: "error", error: errorMessage(e) }),
    );
    const timer = setInterval(sync, POLL_MS);
    addEventListener("focus", sync);
    addEventListener("online", sync);
    const pending = timers.current;
    return () => {
      stopped = true;
      clearInterval(timer);
      removeEventListener("focus", sync);
      removeEventListener("online", sync);
      pending.forEach(clearTimeout);
    };
  }, [pull]);

  // ── saving
  async function conflict(id: string, mine: Content) {
    await pull(id); // adopt what the other device saved
    const theirs = entries.current.get(id);
    if (mine.type === "journal" && theirs && isJournal(theirs)) {
      theirs.data = { ...theirs.data, ...mine };
      dirty.current.set(id, theirs.data);
      schedule(id);
    } else if (mine.type === "page") {
      create({ ...mine, updated: Date.now() });
    }
    touch();
  }

  async function writeOnce(id: string) {
    const mine = dirty.current.get(id);
    const entry = entries.current.get(id);
    if (!mine || !entry) return;
    setState({ save: { kind: "saving" } });
    try {
      const res = await api.putRecord(id, entry.version, await vault.sealRecord(id, mine));
      const now = entries.current.get(id);
      if (now) now.version = res.version;
      // Changed again while this was in flight? Keep it dirty and save again.
      if (dirty.current.get(id) === mine) dirty.current.delete(id);
      else schedule(id);
      setState({ save: dirty.current.size ? { kind: "saving" } : { kind: "saved" } });
    } catch (e) {
      if (e instanceof ApiError && e.code === "version_conflict") {
        dirty.current.delete(id);
        await conflict(id, mine);
        setState({ save: dirty.current.size ? { kind: "saving" } : { kind: "saved" } });
      } else if (e instanceof ApiError && e.code === "record_deleted") {
        entries.current.delete(id);
        dirty.current.delete(id);
        setState({ save: { kind: "saved" } });
      } else if (e instanceof ApiError && e.status !== 0 && e.status < 500) {
        // Refused for good (out of storage, unverified…): keep the change, say why, don't hammer.
        setState({ save: { kind: "error", message: errorMessage(e) } });
      } else {
        setState({ save: { kind: "offline" } });
        timers.current.set(id, setTimeout(() => void flush(id), RETRY_MS));
      }
    }
    touch();
  }

  /** Writes to one record are strictly one after another, so versions never race. */
  function flush(id: string): Promise<void> {
    const next = (chains.current.get(id) ?? Promise.resolve()).then(() => writeOnce(id));
    chains.current.set(id, next);
    return next;
  }

  function schedule(id: string) {
    clearTimeout(timers.current.get(id));
    timers.current.set(id, setTimeout(() => void flush(id), SAVE_DELAY_MS));
  }

  // ── actions
  function edit<T extends Content>(id: string, change: (data: T) => T) {
    const entry = entries.current.get(id);
    if (!entry) return;
    const data = change(entry.data as T);
    entry.data = data;
    dirty.current.set(id, data);
    setState({ save: { kind: "saving" } });
    touch();
    schedule(id);
  }

  function create(data: Content, id: string = crypto.randomUUID()): string {
    entries.current.set(id, { id, version: 0, data });
    dirty.current.set(id, data);
    touch();
    void flush(id);
    return id;
  }

  const createJournal = (pick: Omit<Journal, "type" | "created" | "volume">) => create({ ...NEW_JOURNAL, ...pick, volume: 1, created: Date.now() });
  const editJournal = (id: string, patch: Partial<Omit<Journal, "type" | "created">>) => edit<Journal>(id, (j) => ({ ...j, ...patch }));

  /**
   * The journal to write today's page in, starting from the one picked. If that one is full
   * and today isn't written yet, it moves to the shelf and the next volume starts with the
   * same cover and settings.
   */
  function openForToday(id: string, today = new Date()): string {
    const entry = entries.current.get(id);
    if (!entry || !isJournal(entry)) return id;
    const j = entry.data;
    if (!j.pages || j.shelved) return id;
    const day = localDay(today);
    const days = new Set<string>();
    for (const e of entries.current.values()) if (isPage(e) && e.data.journal === id) days.add(e.data.day);
    if (days.size < j.pages || days.has(day)) return id;
    const next = create({ ...j, volume: j.volume + 1, series: j.series ?? id, shelved: undefined, created: Date.now() });
    editJournal(id, { shelved: Date.now() });
    return next;
  }

  /** Write a day's page: the first change makes the page, later ones edit it. */
  function writePage(journal: string, day: string, patch: { body?: string; pen?: Pen }): string {
    const have = [...entries.current.values()].find((e): e is Entry<Page> => isPage(e) && e.data.journal === journal && e.data.day === day);
    if (have) {
      edit<Page>(have.id, (p) => ({ ...p, ...patch, updated: Date.now() }));
      return have.id;
    }
    return create({ type: "page", journal, day, body: patch.body ?? "", pen: patch.pen, created: Date.now(), updated: Date.now() });
  }

  /** Delete records. Never-saved ones just disappear. */
  async function remove(ids: string[]) {
    for (const id of ids) {
      clearTimeout(timers.current.get(id));
      await chains.current.get(id); // let an in-flight save land first, so the version is right
      const entry = entries.current.get(id);
      dirty.current.delete(id);
      entries.current.delete(id);
      touch();
      if (!entry || entry.version === 0) continue;
      try {
        await api.deleteRecord(id, entry.version);
      } catch (e) {
        setState({ save: { kind: "error", message: errorMessage(e) } });
        await pull().catch(() => {}); // put back whatever the server still has
      }
    }
  }

  /** A journal and every page in it. */
  const removeJournal = (id: string) => remove([id, ...[...entries.current.values()].filter((e) => isPage(e) && e.data.journal === id).map((e) => e.id)]);

  const all = [...entries.current.values()];
  const journals = all.filter(isJournal).sort((a, b) => a.data.created - b.data.created);
  const pages: Entry<Page>[] = all.filter(isPage);

  return {
    ...state,
    journals,
    pages,
    retry: () => {
      setState({ status: "loading" });
      pull().then(
        () => setState({ status: "ready" }),
        (e) => setState({ status: "error", error: errorMessage(e) }),
      );
    },
    createJournal,
    editJournal,
    openForToday,
    writePage,
    removeJournal,
  };
}

export type Journals = ReturnType<typeof useJournals>;
