import { useEffect, useMemo, useRef, useState, type ClipboardEvent, type DragEvent, type TouchEvent } from "react";
import { caretAfter, createHistory, type Change } from "../journal/history";
import type { AddProblem } from "../journal/store";
import { clock, dayToDate, localDay, pageDate, pageDays, PEN_LABEL, promptFor } from "../journal/look";
import type { Journals } from "../journal/store";
import { MAX_PRINTS, PENS, type Entry, type Page, type Pen, type Stroke } from "../journal/types";
import { IconBtn } from "../ui";
import { DoodleLayer, type DrawTool } from "./Doodle";
import { PrintLayer } from "./Prints";
import { journalTitle, shortDay } from "./Sidebar";

const RIBBON = "prefill-journal-ribbon";

/** The page a journal was last left open at on this device, for "Open on: Ribbon page". */
export function ribbonDay(journal: string): string | undefined {
  try {
    return (JSON.parse(localStorage.getItem(RIBBON) ?? "{}") as Record<string, string>)[journal];
  } catch {
    return undefined;
  }
}

function keepRibbon(journal: string, day: string) {
  try {
    const all = JSON.parse(localStorage.getItem(RIBBON) ?? "{}") as Record<string, string>;
    localStorage.setItem(RIBBON, JSON.stringify({ ...all, [journal]: day }));
  } catch {
    /* storage blocked: the ribbon just isn't remembered */
  }
}

/**
 * One day's page in one column. Arrow keys turn pages, 1 to 5 pick a pen, D doodles, E erases,
 * P adds a photo or file, Esc leaves the text so those keys work. On a phone, swipe left or
 * right to turn the page. A stylus always draws; a finger scrolls.
 */
export function Editor({
  store,
  id,
  day,
  onDay,
  onBack,
  onDetails,
  onToggleSidebar,
  sidebarOpen,
}: {
  store: Journals;
  id: string;
  day?: string;
  onDay: (day: string) => void;
  /** Phones only: back to the list. */
  onBack: () => void;
  onDetails: () => void;
  onToggleSidebar: () => void;
  sidebarOpen: boolean;
}) {
  const entry = store.journals.find((j) => j.id === id);
  const [today, setToday] = useState(() => localDay(new Date()));
  useEffect(() => {
    const t = setInterval(() => setToday(localDay(new Date())), 60_000);
    return () => clearInterval(t);
  }, []);

  const j = entry?.data;
  const writable = !!j && !j.shelved;
  const mine = useMemo(() => store.pages.filter((p) => p.data.journal === id), [store.pages, id]);
  // Today is a page only while the journal has room for it (a full one moves to the shelf instead).
  const full = !!j && j.pages > 0 && new Set(mine.map((p) => p.data.day)).size >= j.pages;
  const todayWritable = writable && (!full || mine.some((p) => p.data.day === today));
  const days = pageDays(
    mine.map((p) => p.data.day),
    today,
    todayWritable,
  );

  const asked = day ? days.indexOf(day) : -1;
  const index = asked < 0 ? days.length - 1 : asked;
  const [turn, setTurn] = useState<"next" | "back" | null>(null);
  const go = (to: number) => {
    if (to < 0 || to >= days.length || to === index) return;
    setTurn(to > index ? "next" : "back");
    onDay(days[to]);
  };

  const byDay = (day: string | undefined) => (day ? mine.filter((p) => p.data.day === day).sort((a, b) => a.data.created - b.data.created) : []);
  const right = days[index];
  const rightPages = byDay(right);
  useEffect(() => {
    if (right) keepRibbon(id, right);
    if (right && right !== day) onDay(right);
    setDraw(null);
    setProblems([]);
  }, [id, right]);
  const latestPen = [...mine].sort((a, b) => b.data.updated - a.data.updated)[0]?.data.pen ?? store.settings.pen;
  const [draftPen, setDraftPen] = useState<Pen>(latestPen);
  const pen: Pen = rightPages[0]?.data.pen ?? draftPen;
  const canWrite = writable && !!right;
  const [draw, setDraw] = useState<DrawTool | null>(null);
  const setPen = (p: Pen) => {
    setDraw(null);
    setDraftPen(p);
    if (rightPages[0] && canWrite) store.writePage(id, right, { pen: p });
  };

  // ── photos, video, sound and files
  const picker = useRef<HTMLInputElement>(null);
  const sheet = useRef<HTMLElement>(null);
  const [problems, setProblems] = useState<AddProblem[]>([]);
  const [dropping, setDropping] = useState(false);
  const prints = rightPages[0]?.data.prints ?? [];
  const add = async (files: File[]) => {
    if (!canWrite || !files.length) return;
    setProblems([]);
    const width = sheet.current?.clientWidth ?? 600;
    setProblems(await store.addFiles(id, right, files, width));
  };
  const pickFiles = () => {
    if (!canWrite) return;
    if (prints.length >= MAX_PRINTS) return setProblems([{ name: "This page", why: `A page holds ${MAX_PRINTS} prints. Take one off to add another.` }]);
    picker.current?.click();
  };
  const onDrop = (e: DragEvent) => {
    setDropping(false);
    if (!canWrite || !e.dataTransfer.files.length) return;
    e.preventDefault();
    void add([...e.dataTransfer.files]);
  };
  const onPaste = (e: ClipboardEvent) => {
    const files = [...e.clipboardData.files];
    if (!files.length) return;
    e.preventDefault();
    void add(files);
  };

  const area = useRef<HTMLTextAreaElement>(null);

  // ── undo and redo, for the writing and the drawing
  const [history] = useState(createHistory);
  const [, setSteps] = useState(0);
  const current = (field: Change["field"]) => (field === "body" ? (rightPages[0]?.data.body ?? "") : (rightPages[0]?.data.doodle ?? []));
  const change = (next: { field: "body"; value: string } | { field: "doodle"; value: Stroke[] }) =>
    store.writePage(id, right, { [next.field]: next.value, ...(rightPages[0] ? {} : { pen }) });
  const write = (next: { field: "body"; value: string } | { field: "doodle"; value: Stroke[] }) => {
    history.record(right, { field: next.field, before: current(next.field), after: next.value } as Change);
    change(next);
  };
  const rewind = (which: "undo" | "redo") => {
    if (!canWrite) return;
    const before = rightPages[0]?.data.body ?? "";
    const next = history[which](right, current);
    setSteps((n) => n + 1);
    if (!next) return;
    change(next);
    if (next.field !== "body") return;
    const at = caretAfter(before, next.value);
    requestAnimationFrame(() => (area.current?.focus(), area.current?.setSelectionRange(at, at)));
  };
  const rewindNow = useRef(rewind);
  rewindNow.current = rewind;
  // Undo and redo from the Edit menu, or by shaking a phone, arrive as input events instead of keys.
  useEffect(() => {
    const el = area.current;
    if (!el) return;
    const on = (e: InputEvent) => {
      if (e.inputType !== "historyUndo" && e.inputType !== "historyRedo") return;
      e.preventDefault();
      rewindNow.current(e.inputType === "historyUndo" ? "undo" : "redo");
    };
    el.addEventListener("beforeinput", on);
    return () => el.removeEventListener("beforeinput", on);
  }, [right, canWrite]);

  const keys = useRef({ go, setPen, index, setDraw, pickFiles, draw, canWrite });
  keys.current = { go, setPen, index, setDraw, pickFiles, draw, canWrite };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // Cmd or Ctrl Z undoes, with Shift (or Ctrl Y) redoes. Other fields, like a caption, keep their own.
      const key = e.key.toLowerCase();
      if ((e.metaKey || e.ctrlKey) && !e.altKey && (key === "z" || key === "y")) {
        const el = e.target as HTMLElement;
        if (el !== area.current && (el.isContentEditable || /^(TEXTAREA|INPUT|SELECT)$/.test(el.tagName))) return;
        e.preventDefault();
        rewindNow.current(key === "y" || e.shiftKey ? "redo" : "undo");
        return;
      }
      if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey) return;
      const k = keys.current;
      if (e.key === "Escape") return k.draw ? k.setDraw(null) : (document.activeElement as HTMLElement | null)?.blur();
      const typing = e.target instanceof HTMLElement && (e.target.isContentEditable || /^(TEXTAREA|INPUT|SELECT)$/.test(e.target.tagName));
      if (typing) return;
      if (e.key === "ArrowLeft") k.go(k.index - 1);
      else if (e.key === "ArrowRight") k.go(k.index + 1);
      else if (/^[1-5]$/.test(e.key)) k.setPen(PENS[Number(e.key) - 1]);
      else if (k.canWrite && (e.key === "d" || e.key === "D")) k.setDraw(k.draw === "doodle" ? null : "doodle");
      else if (k.canWrite && (e.key === "e" || e.key === "E")) k.setDraw(k.draw === "eraser" ? null : "eraser");
      else if (k.canWrite && (e.key === "p" || e.key === "P")) k.pickFiles();
      else return;
      e.preventDefault();
    };
    addEventListener("keydown", onKey);
    return () => removeEventListener("keydown", onKey);
  }, []);

  // Swipes on a touch screen: sideways turns the page.
  const touch = useRef<{ x: number; y: number } | null>(null);
  const onTouchStart = (e: TouchEvent) => {
    const t = e.touches[0];
    if (draw || (e.target as Element).closest("[data-print]")) return void (touch.current = null);
    touch.current = e.touches.length === 1 ? { x: t.clientX, y: t.clientY } : null;
  };
  const onTouchEnd = (e: TouchEvent) => {
    const start = touch.current;
    touch.current = null;
    if (!start || getSelection()?.toString()) return;
    const t = e.changedTouches[0];
    const dx = t.clientX - start.x;
    const dy = t.clientY - start.y;
    if (Math.abs(dx) > 60 && Math.abs(dy) < 45) keys.current.go(keys.current.index + (dx < 0 ? 1 : -1));
  };

  if (!entry || !j) return null;

  const number = right ? days.indexOf(right) + 1 : 0;
  const of = j.pages ? ` of ${j.pages}` : "";
  const page = rightPages[0]?.data;
  // A page grows to hold whatever is stuck or drawn low down on it.
  const low = page ? Math.max(0, ...(page.prints ?? []).map((p) => p.y + 360), ...(page.doodle ?? []).flatMap((s) => s.pts.filter((_, i) => i % 2).map((y) => y + 80))) : 0;
  const heading = right ? dayToDate(right).toLocaleDateString("en-GB", { weekday: "long", day: "numeric", month: "long" }) : "";

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <header className="flex min-h-10 shrink-0 flex-wrap items-center gap-1 border-b border-hair pr-2 pl-2 md:flex-nowrap md:pl-3">
        <span className="contents md:hidden">
          <IconBtn icon="chevron-left" label="Back to the list" onClick={onBack} />
        </span>
        {!sidebarOpen && (
          <span className="contents max-md:hidden">
            <IconBtn icon="sidebar" label="Show the sidebar (Alt B)" onClick={onToggleSidebar} />
          </span>
        )}
        <p className="flex min-w-0 flex-1 items-center gap-1.5 pl-1 text-[13px] whitespace-nowrap">
          <button type="button" onClick={onDetails} title="Journal details" className="min-w-0 truncate text-muted hover:text-ink">
            {journalTitle(j)}
          </button>
          <span className="text-muted max-sm:hidden">/</span>
          <span className="font-medium max-sm:hidden">{right ? shortDay(right) : ""}</span>
        </p>
        <IconBtn icon="chevron-left" label="Previous page" disabled={index <= 0} onClick={() => go(index - 1)} />
        <span className="px-1 font-mono text-[12px] whitespace-nowrap text-muted max-lg:hidden">
          {number}
          {of}
        </span>
        <IconBtn icon="chevron-right" label="Next page" disabled={index >= days.length - 1} onClick={() => go(index + 1)} />
        {canWrite && (
          <div className="flex items-center gap-1 max-md:w-full max-md:justify-end max-md:border-t max-md:border-hair">
            <span aria-hidden className="mx-1 h-4 w-px bg-hair max-md:hidden" />
            <IconBtn icon="undo" label="Undo (Ctrl or Cmd Z)" disabled={!history.canUndo(right)} onClick={() => rewind("undo")} />
            <IconBtn icon="undo" label="Redo (Shift Ctrl or Cmd Z)" disabled={!history.canRedo(right)} onClick={() => rewind("redo")} className="[&>svg]:-scale-x-100" />
            <select
              aria-label="Pen (keys 1 to 5)"
              title="Pen (keys 1 to 5)"
              value={pen}
              onChange={(e) => (setPen(e.target.value as Pen), area.current?.focus())}
              className="h-7 cursor-pointer border-0 bg-transparent px-1 text-[13px] hover:bg-hair/60 pointer-coarse:h-10"
            >
              {PENS.map((p) => (
                <option key={p} value={p}>
                  {PEN_LABEL[p]}
                </option>
              ))}
            </select>
            <IconBtn icon="pen" label="Doodle (D)" pressed={draw === "doodle"} onClick={() => setDraw(draw === "doodle" ? null : "doodle")} />
            <IconBtn icon="eraser" label="Eraser (E)" pressed={draw === "eraser"} onClick={() => setDraw(draw === "eraser" ? null : "eraser")} />
            <IconBtn icon="image" label={`Add a photo or file, P (${prints.length} of ${MAX_PRINTS} on this page)`} disabled={prints.length >= MAX_PRINTS} onClick={pickFiles} />
          </div>
        )}
        <input
          ref={picker}
          type="file"
          multiple
          hidden
          accept="image/*,video/*,audio/*,application/pdf,*/*"
          onChange={(e) => {
            const files = [...(e.target.files ?? [])];
            e.target.value = "";
            void add(files);
          }}
        />
      </header>

      <div className="flex min-h-0 flex-1 flex-col overflow-y-auto" onTouchStart={onTouchStart} onTouchEnd={onTouchEnd}>
        <article
          ref={sheet}
          key={right ?? "none"}
          style={low ? { minHeight: low } : undefined}
          onDragOver={(e) => {
            if (!canWrite || !e.dataTransfer.types.includes("Files")) return;
            e.preventDefault();
            setDropping(true);
          }}
          onDragLeave={(e) => !e.currentTarget.contains(e.relatedTarget as Node) && setDropping(false)}
          onDrop={onDrop}
          className={`sheet sheet-${j.paper} mx-auto w-full max-w-[760px] flex-1 shrink-0 ${turn ? "enter-fade" : ""}`}
          aria-label={right ? `Page ${number}, ${pageDate(right)}${right === today ? ", today" : ""}` : "No pages yet"}
          onAnimationEnd={() => setTurn(null)}
        >
          {right ? (
            <>
              <h1 className="flex h-12 items-baseline text-[26px] font-semibold tracking-[-0.02em]">{heading}</h1>
              {j.prompts && right === today && canWrite && (
                <p className="group text-[13.5px] leading-8 text-muted">
                  {promptFor(right)}{" "}
                  <button type="button" onClick={() => store.editJournal(id, { prompts: false })} className="underline opacity-0 group-hover:opacity-100 focus-visible:opacity-100 pointer-coarse:opacity-100">
                    Hide prompts
                  </button>
                </p>
              )}
              {canWrite ? (
                <textarea
                  ref={area}
                  key={right}
                  autoFocus={right === today}
                  aria-label={right === today ? "Today's entry" : `Entry for ${pageDate(right)}`}
                  className={`ink ink-${pen}`}
                  value={page?.body ?? ""}
                  placeholder={page ? "" : "Start writing."}
                  spellCheck
                  onChange={(e) => write({ field: "body", value: e.target.value })}
                  onPaste={onPaste}
                />
              ) : (
                <Body page={rightPages[0]} />
              )}
              {rightPages.slice(1).map((p) => (
                <Also key={p.id} page={p} />
              ))}
              <DoodleLayer
                key={`d-${right}`}
                strokes={page?.doodle ?? []}
                tool={canWrite ? draw : null}
                editable={canWrite}
                penAlways
                onChange={(value: Stroke[]) => write({ field: "doodle", value })}
              />
              <PrintLayer key={`p-${right}`} store={store} journal={id} day={right} prints={prints} colour={j.colour} editable={canWrite && !draw} />
              {dropping && (
                <div aria-hidden className="pointer-events-none absolute inset-3 z-30 flex items-center justify-center border-2 border-dashed border-ink bg-paper/70 font-mono text-[13px]">
                  Drop to add it to this page
                </div>
              )}
              {problems.length > 0 && (
                <div role="alert" className="relative z-30 mt-4 border border-ink bg-paper p-3 text-[13px] leading-[1.5]">
                  {problems.map((p, i) => (
                    <p key={i}>
                      <span className="font-medium">{p.name}:</span> {p.why}
                    </p>
                  ))}
                  <button type="button" onClick={() => setProblems([])} className="mt-1 underline">
                    Dismiss
                  </button>
                </div>
              )}
              {full && right === days.at(-1) && <p className="mt-6 text-[13px] text-muted">Last page. The next day starts Volume {j.volume + 1}.</p>}
            </>
          ) : (
            <p className="text-[13.5px] leading-[1.5] text-muted">This journal has no pages yet.</p>
          )}
        </article>
      </div>
    </div>
  );
}

function Body({ page }: { page?: Entry<Page> }) {
  if (page && !page.data.body.trim() && (page.data.prints?.length || page.data.doodle?.length)) return null;
  if (!page || !page.data.body.trim()) return <p className="text-[13.5px] leading-8 text-muted">Nothing written this day.</p>;
  return <p className={`ink ink-${page.data.pen ?? "fountain"} break-words whitespace-pre-wrap`}>{page.data.body}</p>;
}

/** A second copy of a day, kept when two devices wrote the same page at once. */
function Also({ page }: { page: Entry<Page> }) {
  return (
    <div className="mt-8 border-t border-dashed border-ink pt-2">
      <p className="font-mono text-[11px] leading-6 text-muted">Also written on another device at {clock(page.data.updated)}</p>
      <Body page={page} />
    </div>
  );
}
