import { useEffect, useMemo, useRef, useState, type TouchEvent } from "react";
import { useOnePage } from "../device";
import { clock, localDay, pageDate, pageDays, PEN_LABEL, plateLine, promptFor, wordCount } from "../journal/look";
import type { Journals, SaveState } from "../journal/store";
import { PENS, type Entry, type Journal, type Page, type Pen } from "../journal/types";
import { Kbd, ToolButton } from "../ui";

/**
 * An open journal: two pages side by side, today's on the right. Arrow keys turn pages,
 * 1 to 5 pick a pen, Esc closes. On a phone, or a tablet held upright, one page shows at a
 * time: swipe left or right to turn it, and swipe down from the top to close the journal.
 */
export function Spread({ store, id, startDay, onClose, onDetails }: { store: Journals; id: string; startDay?: string; onClose: () => void; onDetails: () => void }) {
  const onePage = useOnePage();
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

  // The spread opens on the day asked for, or else on the last page, which is today when today can be written.
  const [at, setAt] = useState(() => (startDay && days.includes(startDay) ? days.indexOf(startDay) : days.length - 1));
  const [turn, setTurn] = useState<"next" | "back" | null>(null);
  const index = Math.min(Math.max(at, 0), days.length - 1);
  const go = (to: number) => {
    if (to < 0 || to >= days.length || to === index) return;
    setTurn(to > index ? "next" : "back");
    setAt(to);
  };

  const byDay = (day: string | undefined) => (day ? mine.filter((p) => p.data.day === day).sort((a, b) => a.data.created - b.data.created) : []);
  const right = days[index];
  const left = days[index - 1];
  const rightPages = byDay(right);
  const latestPen = [...mine].sort((a, b) => b.data.updated - a.data.updated)[0]?.data.pen ?? "fountain";
  const [draftPen, setDraftPen] = useState<Pen>(latestPen);
  const pen: Pen = rightPages[0]?.data.pen ?? draftPen;
  const canWrite = writable && !!right;
  const setPen = (p: Pen) => {
    setDraftPen(p);
    if (rightPages[0] && canWrite) store.writePage(id, right, { pen: p });
  };

  const area = useRef<HTMLTextAreaElement>(null);
  const keys = useRef({ go, setPen, index, onClose });
  keys.current = { go, setPen, index, onClose };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey) return;
      const k = keys.current;
      if (e.key === "Escape") return k.onClose();
      const typing = e.target instanceof HTMLElement && (e.target.isContentEditable || /^(TEXTAREA|INPUT|SELECT)$/.test(e.target.tagName));
      if (typing) return;
      if (e.key === "ArrowLeft") k.go(k.index - 1);
      else if (e.key === "ArrowRight") k.go(k.index + 1);
      else if (/^[1-5]$/.test(e.key)) k.setPen(PENS[Number(e.key) - 1]);
      else return;
      e.preventDefault();
    };
    addEventListener("keydown", onKey);
    return () => removeEventListener("keydown", onKey);
  }, []);

  // Swipes on a touch screen: sideways turns the page, down from the top closes the journal.
  const touch = useRef<{ x: number; y: number; top: boolean } | null>(null);
  const onTouchStart = (e: TouchEvent) => {
    const t = e.touches[0];
    touch.current = e.touches.length === 1 ? { x: t.clientX, y: t.clientY, top: t.clientY < 140 } : null;
  };
  const onTouchEnd = (e: TouchEvent) => {
    const start = touch.current;
    touch.current = null;
    if (!start || getSelection()?.toString()) return;
    const t = e.changedTouches[0];
    const dx = t.clientX - start.x;
    const dy = t.clientY - start.y;
    if (Math.abs(dx) > 60 && Math.abs(dy) < 45) keys.current.go(keys.current.index + (dx < 0 ? 1 : -1));
    else if (start.top && dy > 110 && Math.abs(dx) < 60) keys.current.onClose();
  };

  if (!entry || !j) return null;

  const number = (day: string | undefined) => (day ? days.indexOf(day) + 1 : 0);
  const of = j.pages ? ` of ${j.pages}` : "";
  const showLeft = !onePage && !!left;
  const where = showLeft ? `pages ${number(left)} and ${number(right)}${of}` : `page ${number(right)}${of}`;

  return (
    <div className="desk flex min-h-dvh flex-col">
      <header className="flex min-h-12 flex-wrap items-center gap-3 border-b border-ink bg-paper px-4 py-2 sm:px-5">
        <ToolButton onClick={onClose} className="h-8 text-[13px]">
          Close <span className="max-md:hidden"><Kbd>Esc</Kbd></span>
        </ToolButton>
        <span className="text-[14px] font-semibold">{j.name}</span>
        <span className="hidden font-mono text-[12px] text-muted sm:inline">
          {j.volume > 1 ? `vol. ${j.volume} · ` : ""}
          {where}
          {j.shelved ? " · on the shelf" : ""}
        </span>
        <div className="ml-auto flex items-center gap-2">
          <SaveNote save={store.save} />
          <ToolButton onClick={() => go(index - 1)} disabled={index <= 0} aria-label="Previous page" className="h-8 w-8 px-0">
            <svg width="12" height="12" viewBox="0 0 6 6" aria-hidden shape-rendering="crispEdges">
              <path d="M3 0h1v1H3zM2 1h1v1H2zM1 2h1v2H1zM2 4h1v1H2zM3 5h1v1H3z" fill="currentColor" />
            </svg>
          </ToolButton>
          <span className="notch-sm inline-flex h-8 items-center border border-ink bg-paper px-3 text-[13px] font-medium">{right ? pageDate(right) : "No pages"}</span>
          <ToolButton onClick={() => go(index + 1)} disabled={index >= days.length - 1} aria-label="Next page" className="h-8 w-8 px-0">
            <svg width="12" height="12" viewBox="0 0 6 6" aria-hidden shape-rendering="crispEdges">
              <path d="M2 0h1v1H2zM3 1h1v1H3zM4 2h1v2H4zM3 4h1v1H3zM2 5h1v1H2z" fill="currentColor" />
            </svg>
          </ToolButton>
          <ToolButton onClick={onDetails} className="h-8 text-[13px]">
            Details
          </ToolButton>
        </div>
      </header>

      <main className="flex flex-1 justify-center px-3 pt-6 pb-5 sm:px-6 md:pt-9" onTouchStart={onTouchStart} onTouchEnd={onTouchEnd}>
        <div className="spread-open relative isolate flex w-full max-w-[1120px] items-start border border-ink shadow-[0_2px_0_var(--color-sheet),0_3px_0_var(--color-ink),0_5px_0_var(--color-sheet),0_6px_0_var(--color-ink),0_8px_0_var(--color-sheet),0_9px_0_var(--color-ink)]">
          <div aria-hidden className={`absolute -inset-3.5 -z-10 border border-ink cover-${j.cover}`} />
          <article
            key={`l-${left ?? "cover"}`}
            className={`sheet sheet-${j.paper} min-h-[640px] flex-1 self-stretch border-r border-ink ${onePage ? "hidden" : "block"} ${turn === "back" ? "turn-back" : ""}`}
            aria-label={left ? `Page ${number(left)}, ${pageDate(left)}` : "Inside the cover"}
          >
            {left ? <ReadPage day={left} n={number(left)} pages={byDay(left)} today={today} /> : <InsideCover journal={j} />}
          </article>
          <article
            key={`r-${right ?? "none"}`}
            className={`sheet sheet-${j.paper} min-h-[calc(100dvh-190px)] flex-1 self-stretch md:min-h-[640px] ${onePage ? "border-l-[10px] border-l-ink" : ""} ${turn === "next" ? "turn-next" : turn === "back" && onePage ? "turn-back" : ""}`}
            aria-label={right ? `Page ${number(right)}, ${pageDate(right)}${right === today ? ", today" : ""}` : "No pages yet"}
            onAnimationEnd={() => setTurn(null)}
          >
            {j.ribbon && (
              <span aria-hidden className="absolute -top-px right-[62px] h-[110px] w-2.5 bg-ink [clip-path:polygon(0_0,100%_0,100%_100%,50%_88%,0_100%)]" />
            )}
            {right ? (
              <>
                <div className="flex h-12 items-baseline justify-between pr-10">
                  <span className="text-[20px] font-semibold">{pageDate(right)}</span>
                  <span className="font-mono text-[12px] text-muted">
                    p. {number(right)} · {right === today ? "today" : rightPages[0] ? clock(rightPages[0].data.created) : ""}
                  </span>
                </div>
                {j.prompts && right === today && canWrite && (
                  <p className="font-mono text-[13px] leading-8 text-muted">
                    Prompt: {promptFor(right)}{" "}
                    <button type="button" onClick={() => store.editJournal(id, { prompts: false })} className="text-ink underline">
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
                    value={rightPages[0]?.data.body ?? ""}
                    placeholder={rightPages[0] ? "" : "Just start typing."}
                    spellCheck
                    onChange={(e) => store.writePage(id, right, { body: e.target.value, ...(rightPages[0] ? {} : { pen }) })}
                  />
                ) : (
                  <Body page={rightPages[0]} />
                )}
                {rightPages.slice(1).map((p) => (
                  <Also key={p.id} page={p} />
                ))}
                <div className="absolute right-12 bottom-[22px] left-12 flex justify-between font-mono text-[11px] text-muted max-sm:right-[22px] max-sm:left-[22px]">
                  <span>
                    {PEN_LABEL[pen]} · {wordCount(rightPages[0]?.data.body ?? "")} words
                  </span>
                  {full && right === days.at(-1) && j.pages > 0 && <span>Last page. The next day starts Volume {j.volume + 1}.</span>}
                </div>
              </>
            ) : (
              <p className="text-[13.5px] leading-[1.5] text-muted">This journal has no pages yet.</p>
            )}
          </article>
        </div>
      </main>

      {canWrite && (
        <nav aria-label="Pen tray" className="sticky bottom-0 flex justify-center px-3 pb-[max(14px,env(safe-area-inset-bottom))] md:px-6 md:pb-[22px]">
          <div className="flex max-w-full items-end gap-1 overflow-x-auto border border-ink bg-paper px-2 py-1.5 shadow-[3px_3px_0_var(--color-ink)] md:px-2.5 md:py-2">
            {PENS.map((p, i) => (
              <button key={p} type="button" className="pen" aria-pressed={pen === p} onClick={() => (setPen(p), area.current?.focus())}>
                <PenIcon pen={p} />
                <span>{PEN_LABEL[p]}</span>
                <span className="kbd text-[10px] max-md:hidden">{i + 1}</span>
              </button>
            ))}
          </div>
        </nav>
      )}
    </div>
  );
}

function ReadPage({ day, n, pages, today }: { day: string; n: number; pages: Entry<Page>[]; today: string }) {
  const first = pages[0];
  return (
    <>
      <div className="flex h-12 items-baseline justify-between">
        <span className="text-[20px] font-semibold">{pageDate(day)}</span>
        <span className="font-mono text-[12px] text-muted">
          p. {n} · {day === today ? "today" : first ? clock(first.data.created) : ""}
        </span>
      </div>
      <Body page={first} />
      {pages.slice(1).map((p) => (
        <Also key={p.id} page={p} />
      ))}
      {first && <span className="absolute bottom-[22px] left-12 font-mono text-[11px] text-muted">{PEN_LABEL[first.data.pen ?? "fountain"]}</span>}
    </>
  );
}

function Body({ page }: { page?: Entry<Page> }) {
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

function InsideCover({ journal }: { journal: Journal }) {
  return (
    <div className="flex h-full min-h-[540px] flex-col justify-end gap-1 font-mono text-[12px] text-muted">
      <span className="text-[14px] font-semibold text-ink">{journal.name}</span>
      <span>{plateLine(journal)}</span>
      <span>Started {new Date(journal.created).toLocaleDateString([], { day: "numeric", month: "long", year: "numeric" })}</span>
    </div>
  );
}

function SaveNote({ save }: { save: SaveState }) {
  const text =
    save.kind === "saved" ? "Saved · encrypted" : save.kind === "saving" ? "Saving…" : save.kind === "offline" ? "Offline, will retry" : save.message;
  return (
    <span role="status" className={`mr-1 hidden font-mono text-[12px] lg:inline ${save.kind === "error" ? "bg-ink px-1.5 text-paper" : "text-muted"}`}>
      {text}
    </span>
  );
}

const TIPS: Record<Pen, { w: number; tip: string }> = {
  fountain: { w: 6, tip: "polygon(50% 100%,0 60%,0 0,100% 0,100% 60%)" },
  ballpoint: { w: 5, tip: "polygon(50% 100%,0 70%,0 0,100% 0,100% 70%)" },
  typewriter: { w: 10, tip: "none" },
  pencil: { w: 6, tip: "polygon(50% 100%,0 55%,0 0,100% 0,100% 55%)" },
  highlighter: { w: 12, tip: "polygon(0 70%,100% 40%,100% 0,0 0)" },
};

function PenIcon({ pen }: { pen: Pen }) {
  const { w, tip } = TIPS[pen];
  return (
    <span
      aria-hidden
      className={`block h-[34px] ${pen === "pencil" ? "bg-[repeating-linear-gradient(0deg,var(--color-ink)_0_2px,var(--color-desk-dot)_2px_4px)]" : "bg-ink"}`}
      style={{ width: w, clipPath: tip }}
    />
  );
}
