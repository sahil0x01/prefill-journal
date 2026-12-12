import { useCallback, useEffect, useReducer, useRef } from "react";
import { api, ApiError, errorMessage } from "../api";
import { vault } from "../crypto/client";
import { report } from "../report";
import { fileKind, holdUrl, maxFileBytes, readFile, shrinkPhoto, storageInfo, uploadFile } from "./files";
import { localDay } from "./look";
import {
  isContent,
  isFile,
  isJournal,
  isPage,
  isSettings,
  DEFAULT_SETTINGS,
  MAX_PRINTS,
  type Content,
  type Entry,
  type FileRec,
  type Journal,
  type Page,
  type Pen,
  type Print,
  type Settings,
  type Stroke,
} from "./types";

export type Status = "loading" | "ready" | "error";
/** `error` carries a message; `offline` means the write is waiting to retry. */
export type SaveState = { kind: "saved" } | { kind: "saving" } | { kind: "offline" } | { kind: "error"; message: string };

const SAVE_DELAY_MS = 600;
const RETRY_MS = 5000;
const POLL_MS = 15000;

/** Files whose stored bytes still have to be deleted, kept across reloads until the bucket says yes. */
const PENDING_BLOBS = "prefill-journal-blobs-to-free";
const pendingBlobs = (): string[] => {
  try {
    return JSON.parse(localStorage.getItem(PENDING_BLOBS) ?? "[]");
  } catch {
    return [];
  }
};
const remember = (id: string) => localStorage.setItem(PENDING_BLOBS, JSON.stringify([...new Set([...pendingBlobs(), id])]));
const forget = (id: string) => localStorage.setItem(PENDING_BLOBS, JSON.stringify(pendingBlobs().filter((x) => x !== id)));

/** How far a new print has developed: 0 blank while it encrypts, 1 faint while it uploads, 2 nearly there. Absent once done. */
export type Developing = 0 | 1 | 2;

/** What can go wrong adding a file, said to the person. */
export type AddProblem = { name: string; why: string };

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
  const developing = useRef(new Map<string, Developing>());
  /** The last refusal for a record that the server won't take as it is (out of storage…). */
  const refused = useRef(new Map<string, unknown>());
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
      () => {
        if (stopped) return;
        setState({ status: "ready" });
        for (const id of pendingBlobs()) void freeBlob(id);
      },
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
    if ((mine.type === "journal" || mine.type === "settings") && theirs && theirs.data.type === mine.type) {
      theirs.data = { ...theirs.data, ...mine } as Content;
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
        refused.current.set(id, e);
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
  function writePage(journal: string, day: string, patch: { body?: string; pen?: Pen; prints?: Print[]; doodle?: Stroke[] }): string {
    const have = [...entries.current.values()].find((e): e is Entry<Page> => isPage(e) && e.data.journal === journal && e.data.day === day);
    if (have) {
      edit<Page>(have.id, (p) => ({ ...p, ...patch, updated: Date.now() }));
      return have.id;
    }
    return create({ type: "page", journal, day, body: "", ...patch, created: Date.now(), updated: Date.now() });
  }

  const pageFor = (journal: string, day: string) =>
    [...entries.current.values()].find((e): e is Entry<Page> => isPage(e) && e.data.journal === journal && e.data.day === day);

  /** Change the prints on a day's page. */
  function setPrints(journal: string, day: string, change: (prints: Print[]) => Print[]) {
    writePage(journal, day, { prints: change(pageFor(journal, day)?.data.prints ?? []) });
  }

  /**
   * Stick files onto a day's page. Each one is encrypted here, then kept as a record of its own
   * (small ones) or in object storage (big ones), and its print develops while that happens.
   * Photos bigger than the size a page needs are resized first. Returns what couldn't be added.
   */
  async function addFiles(journal: string, day: string, files: File[], pageWidth = 600): Promise<AddProblem[]> {
    const j = entries.current.get(journal);
    if (!j || !isJournal(j)) return [];
    const problems: AddProblem[] = [];
    const room = MAX_PRINTS - (pageFor(journal, day)?.data.prints?.length ?? 0);
    if (files.length > room) {
      for (const f of files.slice(Math.max(room, 0))) problems.push({ name: f.name || "file", why: `A page holds ${MAX_PRINTS} prints.` });
      files = files.slice(0, Math.max(room, 0));
    }
    let max: number;
    let external: boolean;
    try {
      external = (await storageInfo()).enabled;
      max = await maxFileBytes();
    } catch (e) {
      return [...problems, ...files.map((f) => ({ name: f.name || "file", why: errorMessage(e) }))];
    }
    const style = j.data.printStyle ?? "instant";
    const stick = j.data.stick ?? "tape";
    await Promise.all(
      files.map(async (picked) => {
        const name = picked.name || "file";
        const f = await shrinkPhoto(picked);
        if (f.size === 0) return problems.push({ name, why: "It's empty." });
        if (f.size > max) return problems.push({ name, why: `It's over ${Math.round(max / 1024 / 1024)} MB.` });
        const id = crypto.randomUUID();
        if (fileKind(f.type, f.name) === "image") holdUrl(id, f);
        // The print goes on the page straight away, blank, and develops as the file is kept.
        const placed = pageFor(journal, day)?.data.prints ?? [];
        const n = placed.length;
        const x = Math.min(0.62, Math.max(0.04, 0.5 - (180 / pageWidth) * 0.5 + (n % 2 ? 0.22 : -0.18)));
        developing.current.set(id, 0);
        setPrints(journal, day, (ps) => [...ps, { file: id, style, stick, x, y: 96 + Math.floor(n / 2) * 250 + (n % 2) * 40, tilt: n % 2 ? 2.5 : -2 }]);
        try {
          if (external) {
            await uploadFile(id, f, (step) => (developing.current.set(id, step), touch()));
            create({ type: "file", name: f.name || name, mime: f.type || "application/octet-stream", size: f.size, data: "", ext: true, created: Date.now() }, id);
          } else {
            const rec = await readFile(f);
            if (!rec) throw new ApiError("invalid_blob", 400);
            developing.current.set(id, 1);
            touch();
            create({ ...rec, created: Date.now() }, id);
            await chains.current.get(id);
            const no = refused.current.get(id);
            if (no) {
              refused.current.delete(id);
              entries.current.delete(id);
              dirty.current.delete(id);
              setState({ save: dirty.current.size ? { kind: "saving" } : { kind: "saved" } });
              throw no;
            }
          }
          developing.current.delete(id);
          touch();
        } catch (e) {
          developing.current.delete(id);
          if (external) void api.deleteBlob(id).catch(() => {}); // free room reserved by a half-done upload
          if (!(e instanceof ApiError && e.status !== 0 && e.status < 500)) void report("upload", e, { size: f.size > 50 << 20 ? ">50MB" : f.size > 10 << 20 ? ">10MB" : "<=10MB" });
          setPrints(journal, day, (ps) => ps.filter((p) => p.file !== id));
          problems.push({ name, why: errorMessage(e) });
        }
      }),
    );
    return problems;
  }

  /** Take a print off a page. Its file goes too, unless another copy of the page still shows it. */
  function removePrint(journal: string, day: string, file: string) {
    setPrints(journal, day, (ps) => ps.filter((p) => p.file !== file));
    const used = [...entries.current.values()].some((e) => isPage(e) && e.data.prints?.some((p) => p.file === file));
    if (!used) void remove([file]);
  }

  /** Give a deleted file's room back. If the bucket can't be reached it is remembered and retried. */
  async function freeBlob(id: string) {
    try {
      await api.deleteBlob(id);
      forget(id);
    } catch (e) {
      if (e instanceof ApiError && e.status === 404) forget(id);
      else remember(id);
    }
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
      const external = !!entry && isFile(entry) && !!entry.data.ext;
      if (!entry || entry.version === 0) {
        if (external) void freeBlob(id);
        continue;
      }
      try {
        await api.deleteRecord(id, entry.version);
        if (external) void freeBlob(id);
      } catch (e) {
        setState({ save: { kind: "error", message: errorMessage(e) } });
        await pull().catch(() => {}); // put back whatever the server still has
      }
    }
  }

  /** A journal and every page in it. */
  const removeJournal = (id: string) => {
    const pages = [...entries.current.values()].filter((e): e is Entry<Page> => isPage(e) && e.data.journal === id);
    const files = pages.flatMap((p) => p.data.prints?.map((x) => x.file) ?? []);
    return remove([id, ...pages.map((p) => p.id), ...files]);
  };

  const all = [...entries.current.values()];
  const journals = all.filter(isJournal).sort((a, b) => a.data.created - b.data.created);
  const pages: Entry<Page>[] = all.filter(isPage);
  const files = new Map(all.filter(isFile).map((e) => [e.id, e as Entry<FileRec>]));
  const settingsEntry = all.filter(isSettings).sort((a, b) => b.data.updated - a.data.updated)[0];
  const settings: Settings = { ...DEFAULT_SETTINGS, ...settingsEntry?.data };

  /** Change a setting. The first change makes the settings record. */
  function saveSettings(patch: Partial<Omit<Settings, "type" | "updated">>) {
    if (settingsEntry) edit<Settings>(settingsEntry.id, (s) => ({ ...DEFAULT_SETTINGS, ...s, ...patch, updated: Date.now() }));
    else create({ ...DEFAULT_SETTINGS, ...patch, updated: Date.now() });
  }

  /** Save every waiting change now, before the keys leave memory. */
  async function flushAll() {
    for (const id of dirty.current.keys()) clearTimeout(timers.current.get(id));
    await Promise.all([...dirty.current.keys()].map((id) => flush(id)));
  }

  return {
    ...state,
    journals,
    pages,
    files,
    settings,
    saveSettings,
    flushAll,
    /** How far each new print has developed, by file id. */
    developing: developing.current,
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
    setPrints,
    addFiles,
    removePrint,
    removeJournal,
  };
}

export type Journals = ReturnType<typeof useJournals>;
