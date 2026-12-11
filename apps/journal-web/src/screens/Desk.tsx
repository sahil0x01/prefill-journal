import { useEffect, useRef, useState } from "react";
import type { Me } from "../api";
import { usePhone } from "../device";
import { Book } from "../journal/Book";
import { DESK_SIZE, deskHeading, fillPercent, lastWritten, onThisDay, plateLine, usage, usedLine } from "../journal/look";
import { NEW_JOURNAL, useJournals, type SaveState } from "../journal/store";
import type { Entry, Journal } from "../journal/types";
import { FormError, Kbd, Loading, ToolButton } from "../ui";
import { Calendar, OnThisDay } from "./Calendar";
import { JournalForm, type JournalPick } from "./JournalForm";
import { BottomBar, TopBar, type Tab } from "./Nav";
import { Search } from "./Search";
import { Settings } from "./Settings";
import { ribbonDay, Spread } from "./Spread";

type View =
  | { kind: "desk" }
  | { kind: "calendar"; focus?: string }
  | { kind: "new"; name: string }
  | { kind: "open"; id: string; day?: string; from?: "desk" | "calendar" }
  | { kind: "edit"; id: string; from: "desk" | "open" }
  | { kind: "settings" };

/** Home once signed in and unlocked: the journals in use on the desk, full ones on the shelf. */
export function Desk({
  me,
  onLogout,
  onLock,
  onOpenSecurity,
  startIn = "desk",
}: {
  me: Me;
  onLogout: () => void;
  onLock: () => void;
  onOpenSecurity: (section?: string, from?: "desk" | "settings") => void;
  startIn?: "desk" | "settings";
}) {
  const store = useJournals();
  useSettingsEffects(store, onLock);
  const [view, setView] = useState<View>({ kind: startIn });
  const [searching, setSearching] = useState(false);
  const [today, setToday] = useState(() => new Date());
  const phone = usePhone();

  // The heading and "last written" follow the date if the tab stays open past midnight.
  useEffect(() => {
    const t = setInterval(() => setToday(new Date()), 60_000);
    return () => clearInterval(t);
  }, []);

  // Ctrl K (or Cmd K) searches from anywhere; T opens today's page from the desk.
  const todayKey = useRef<() => void>(() => {});
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setSearching((v) => !v);
        return;
      }
      if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey || e.key.toLowerCase() !== "t") return;
      if (e.target instanceof HTMLElement && (e.target.isContentEditable || /^(TEXTAREA|INPUT|SELECT)$/.test(e.target.tagName))) return;
      e.preventDefault();
      todayKey.current();
    };
    addEventListener("keydown", onKey);
    return () => removeEventListener("keydown", onKey);
  }, []);

  if (store.status === "loading") return <Loading label="Opening your journals" />;
  if (store.status === "error")
    return (
      <main className="desk grid min-h-dvh place-items-center px-6">
        <div className="flex max-w-sm flex-col gap-4 border border-ink bg-paper p-6">
          <h1 className="text-[17px] font-semibold">Your journals didn't open</h1>
          <FormError>{store.error}</FormError>
          <ToolButton primary onClick={store.retry} className="self-start">
            Try again
          </ToolButton>
        </div>
      </main>
    );

  const toDesk = () => setView({ kind: "desk" });
  /** Open a journal on today's page; a full one moves to the shelf and its next volume opens. */
  const openToday = (id: string) =>
    store.settings.openOn === "ribbon" && ribbonDay(id) ? setView({ kind: "open", id, day: ribbonDay(id) }) : setView({ kind: "open", id: store.openForToday(id, today) });
  /** Open a journal on a given day, from the calendar or search. */
  const openDay = (id: string, day: string, from: "desk" | "calendar" = "desk") => (setSearching(false), setView({ kind: "open", id, day, from }));
  const search = searching && <Search store={store} today={today} onClose={() => setSearching(false)} onOpen={(id, day) => openDay(id, day, view.kind === "calendar" ? "calendar" : "desk")} onGoto={(day) => (setSearching(false), setView({ kind: "calendar", focus: day }))} />;
  const opened = view.kind === "open" ? store.journals.find((j) => j.id === view.id) : undefined;
  if (opened && view.kind === "open")
    return (
      <>
        <Spread
          key={`${opened.id}-${view.day ?? ""}`}
          store={store}
          id={opened.id}
          startDay={view.day}
          onClose={() => (view.from === "calendar" ? setView({ kind: "calendar", focus: view.day }) : toDesk())}
          onDetails={() => setView({ kind: "edit", id: opened.id, from: "open" })}
        />
        {search}
      </>
    );

  const editing = view.kind === "edit" ? store.journals.find((j) => j.id === view.id) : undefined;
  if (view.kind === "new" || editing) {
    const back = () => (view.kind === "edit" && view.from === "open" ? setView({ kind: "open", id: view.id }) : toDesk());
    const { pages, prompts, colour } = store.settings;
    const start: JournalPick = editing ? editing.data : { ...NEW_JOURNAL, pages, prompts, colour, name: view.kind === "new" ? view.name : "" };
    return (
      <JournalForm
        key={editing?.id ?? "new"}
        start={start}
        editing={!!editing}
        used={editing ? usage(editing.id, store.pages).used : 0}
        onCancel={back}
        onSave={(pick) => {
          if (editing) store.editJournal(editing.id, pick);
          else store.createJournal(pick);
          back();
        }}
        onDelete={editing ? () => (void store.removeJournal(editing.id), toDesk()) : undefined}
      />
    );
  }

  if (view.kind === "settings") return <Settings me={me} store={store} onBack={toDesk} onAccount={(section) => onOpenSecurity(section, "settings")} />;

  const onDesk = store.journals.filter((j) => !j.data.shelved);
  const shelf = store.journals.filter((j) => j.data.shelved);
  const { kicker, title } = deskHeading(today);
  // Today's journal is the one written in most recently, or the first on the desk.
  const latest = [...store.pages].sort((a, b) => b.data.updated - a.data.updated).find((p) => onDesk.some((j) => j.id === p.data.journal));
  const daily = onDesk.find((j) => j.id === latest?.data.journal) ?? onDesk[0];
  todayKey.current = () => daily && openToday(daily.id);
  const open = (j: Entry<Journal>) => (j.data.shelved ? setView({ kind: "open", id: j.id }) : openToday(j.id));
  const tab: Tab = view.kind === "calendar" ? "calendar" : "desk";
  const onTab = (t: Tab) => {
    if (t === "settings") return setView({ kind: "settings" });
    if (t === "search") return setSearching(true);
    setSearching(false);
    setView(t === "calendar" ? { kind: "calendar" } : { kind: "desk" });
  };
  const journalName = (p: { data: { journal: string } }) => {
    const j = store.journals.find((x) => x.id === p.data.journal)?.data;
    return j ? `${j.name || "Untitled"}${j.volume > 1 ? ` ${j.volume}` : ""}` : "";
  };
  const memories = store.settings.onThisDay ? onThisDay(store.pages, today).slice(0, 2) : [];

  const bar = (
    <TopBar tab={searching ? "search" : tab} onTab={onTab} note={<Saving save={store.save} />}>
      <ToolButton onClick={onLogout} className="hidden md:inline-flex" title={me.user.email}>
        Log out
      </ToolButton>
      <ToolButton primary onClick={() => setView({ kind: "new", name: "" })}>
        New journal
      </ToolButton>
    </TopBar>
  );

  if (view.kind === "calendar")
    return (
      <div className="desk flex min-h-dvh flex-col">
        {bar}
        <Calendar key={view.focus ?? "now"} store={store} today={today} focus={view.focus} onOpen={(id, day) => openDay(id, day, "calendar")} />
        <BottomBar tab={searching ? "search" : "calendar"} onTab={onTab} />
        {search}
      </div>
    );

  return (
    <div className="desk flex min-h-dvh flex-col">
      {bar}

      <main className="mx-auto flex w-full max-w-[1160px] flex-1 flex-col gap-8 px-4 pt-6 pb-24 sm:px-10 md:gap-10 md:pt-10 md:pb-14">
        <div className="flex flex-wrap items-end justify-between gap-5 md:gap-6">
        <div>
          <p className="mb-2 font-mono text-[13px] text-muted">{kicker}</p>
          <h1 className="text-[28px] font-semibold tracking-[-0.025em] md:text-[34px]">{title}</h1>
          {store.journals.length > 0 && (
            <p className="mt-2.5 font-mono text-[13px]">
              {onDesk.length} {onDesk.length === 1 ? "journal" : "journals"} on the desk · {shelf.length} on the shelf · encrypted on this device
            </p>
          )}
        </div>
        {daily && (
          <ToolButton primary onClick={() => openToday(daily.id)} className="h-11 px-[18px] text-[14.5px] max-md:w-full">
            Write today's page in {daily.data.name} <span className="max-md:hidden"><Kbd>T</Kbd></span>
          </ToolButton>
        )}
        </div>

        {store.journals.length === 0 ? (
          <EmptyDesk onDaily={() => setView({ kind: "new", name: "Daily" })} onOwn={() => setView({ kind: "new", name: "" })} />
        ) : (
          <>
            <section aria-labelledby="desk-h">
              <h2 id="desk-h" className="mb-[22px] text-[15px] font-semibold">
                On the desk
              </h2>
              <div className="grid grid-cols-2 items-end gap-x-5 gap-y-9 pb-5 md:flex md:flex-wrap md:gap-x-12 md:gap-y-11">
                {onDesk.map((j) => (
                  <DeskBook key={j.id} journal={j} pages={store.pages} today={today} scale={phone ? 0.86 : 1} onOpen={() => open(j)} />
                ))}
                <button
                  type="button"
                  onClick={() => setView({ kind: "new", name: "" })}
                  className="mb-14 flex h-[180px] w-full max-w-[150px] flex-col items-center justify-center gap-2.5 border border-dashed border-ink text-[14px] font-medium hover:bg-paper md:h-[212px] md:w-[150px]"
                >
                  <Plus />
                  New journal
                </button>
              </div>
            </section>
            {memories.length > 0 && <OnThisDay pages={memories} nameOf={journalName} today={today} onOpen={(id, day) => openDay(id, day)} />}
            <Shelf journals={shelf} onOpen={open} />
          </>
        )}
      </main>
      <BottomBar tab={searching ? "search" : "desk"} onTab={onTab} />
      {search}
    </div>
  );
}

function DeskBook({ journal, pages, today, scale, onOpen }: { journal: Entry<Journal>; pages: Parameters<typeof usage>[1]; today: Date; scale: number; onOpen: () => void }) {
  const j = journal.data;
  const [w, h] = DESK_SIZE[j.size].map((n) => Math.round(n * scale));
  const { used, last } = usage(journal.id, pages);
  const pct = fillPercent(used, j.pages);
  const sub = plateLine(j);
  return (
    <div className="flex flex-col gap-[30px]">
      <Book journal={j} width={w} height={h} sub={sub} label={`Open ${j.name}, ${sub}`} onClick={onOpen} />
      <div className="flex flex-col gap-1.5" style={{ width: w }}>
        <div className="flex justify-between gap-2 font-mono text-[12px]">
          <span>{usedLine(used, j.pages)}</span>
          <span>{lastWritten(last, today)}</span>
        </div>
        <div role="img" aria-label={j.pages ? `${pct} percent of the pages used` : "Endless journal"} className="h-1.5 border border-ink bg-sheet">
          {j.pages ? (
            <div className="h-full bg-ink" style={{ width: `${pct}%` }} />
          ) : (
            <div className="h-full w-full bg-[repeating-linear-gradient(90deg,var(--color-ink)_0_2px,transparent_2px_5px)]" />
          )}
        </div>
      </div>
    </div>
  );
}

function Shelf({ journals, onOpen }: { journals: Entry<Journal>[]; onOpen: (j: Entry<Journal>) => void }) {
  return (
    <section aria-labelledby="shelf-h" className="flex flex-col gap-3.5 border border-ink bg-paper px-5 py-[18px] shadow-[3px_3px_0_var(--color-ink)]">
      <h2 id="shelf-h" className="flex items-center gap-2.5 text-[15px] font-semibold">
        The shelf <span className="font-mono text-[12px] font-normal text-muted">full journals, still readable</span>
      </h2>
      <div className="flex items-end gap-1.5 overflow-x-auto border-b-4 border-ink px-2">
        {journals.map((j) => (
          <button
            key={j.id}
            type="button"
            onClick={() => onOpen(j)}
            aria-label={`${j.data.name}, volume ${j.data.volume}`}
            className={`flex h-[120px] w-[30px] items-center justify-center border border-ink cover-${j.data.cover}`}
          >
            <span className="bg-sheet px-px py-1 font-mono text-[11px] [writing-mode:vertical-rl]">
              {j.data.name} {j.data.volume}
            </span>
          </button>
        ))}
        <span className="flex-1" />
        <span className="hidden max-w-[200px] pb-2 text-right font-mono text-[12px] sm:inline">When a journal fills up, it moves here and Volume 2 starts.</span>
      </div>
    </section>
  );
}

function EmptyDesk({ onDaily, onOwn }: { onDaily: () => void; onOwn: () => void }) {
  return (
    <section className="flex flex-col items-center justify-center gap-[22px] py-10 text-center">
      <div aria-hidden className="flex h-[210px] w-[150px] items-center justify-center border border-dashed border-ink">
        <Plus size={24} />
      </div>
      <div className="flex max-w-[360px] flex-col gap-2">
        <p className="text-[17px] font-semibold">Your desk is clear</p>
        <p className="text-[13.5px] leading-[1.5]">Start with one journal. Most people pick a Daily: one page a day, whatever happened.</p>
      </div>
      <div className="flex flex-wrap justify-center gap-2.5">
        <ToolButton primary onClick={onDaily}>
          Start a Daily journal
        </ToolButton>
        <ToolButton onClick={onOwn}>Design my own</ToolButton>
      </div>
    </section>
  );
}

function Saving({ save }: { save: SaveState }) {
  if (save.kind === "saved") return null;
  const text = save.kind === "saving" ? "Saving…" : save.kind === "offline" ? "Offline, will retry" : save.message;
  return (
    <span role="status" className={`border px-1.5 py-0.5 font-mono text-[12px] ${save.kind === "error" ? "border-ink bg-ink text-paper" : "border-hair text-muted"}`}>
      {text}
    </span>
  );
}

const Plus = ({ size = 20 }: { size?: number }) => (
  <svg width={size} height={size} viewBox="0 0 10 10" aria-hidden shape-rendering="crispEdges">
    <path d="M4 1h2v8H4zM1 4h8v2H1z" fill="currentColor" />
  </svg>
);

/**
 * The settings that act on the whole app: text size, motion and desk surface as attributes on
 * the page, the page hidden while the window is in the background, and locking after a while
 * without use (unsaved changes are saved first, then the keys leave memory).
 */
function useSettingsEffects(store: ReturnType<typeof useJournals>, onLock: () => void) {
  const { textSize, motion, desk, hideOnBlur, lockAfter } = store.settings;
  useEffect(() => {
    const root = document.documentElement;
    root.dataset.text = textSize;
    root.dataset.motion = motion ? "on" : "off";
    root.dataset.desk = desk;
  }, [textSize, motion, desk]);

  useEffect(() => {
    if (!hideOnBlur) return;
    const hide = () => document.body.classList.add("hidden-page");
    const show = () => document.body.classList.remove("hidden-page");
    addEventListener("blur", hide);
    addEventListener("focus", show);
    return () => {
      removeEventListener("blur", hide);
      removeEventListener("focus", show);
      show();
    };
  }, [hideOnBlur]);

  const flush = useRef(store.flushAll);
  flush.current = store.flushAll;
  const lock = useRef(onLock);
  lock.current = onLock;
  useEffect(() => {
    if (!lockAfter) return;
    let last = Date.now();
    const seen = () => (last = Date.now());
    const events = ["pointerdown", "keydown", "wheel", "touchstart"] as const;
    for (const e of events) addEventListener(e, seen, { passive: true });
    const timer = setInterval(() => {
      if (Date.now() - last < lockAfter * 60_000) return;
      clearInterval(timer);
      void flush.current().finally(() => lock.current());
    }, 15_000);
    return () => {
      clearInterval(timer);
      for (const e of events) removeEventListener(e, seen);
    };
  }, [lockAfter]);
}
