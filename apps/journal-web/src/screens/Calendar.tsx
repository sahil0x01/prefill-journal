import { useMemo, useState } from "react";
import { currentRun, dayToDate, firstLine, localDay, longestRun, MONTH_NAMES, monthGrid, monthTitle, onThisDay, pageDate, wordCount } from "../journal/look";
import type { Journals } from "../journal/store";
import type { Entry, Journal, Page } from "../journal/types";
import { ToolButton } from "../ui";

/** Every volume of a journal shares one series key: the id of Volume 1. */
export const seriesOf = (j: Entry<Journal>) => j.data.series ?? j.id;

/** The journals to filter by, one chip per series, named after its newest volume. */
export function seriesList(journals: Entry<Journal>[]): { key: string; name: string }[] {
  const by = new Map<string, Entry<Journal>>();
  for (const j of journals) {
    const k = seriesOf(j);
    const seen = by.get(k);
    if (!seen || j.data.volume > seen.data.volume) by.set(k, j);
  }
  return [...by.entries()].map(([key, j]) => ({ key, name: j.data.name || "Untitled" }));
}

/**
 * Browse by date, like a journal's contents page: a month grid where a dot means a page
 * was written, the day's first lines underneath, a year of squares, and On this day.
 */
export function Calendar({ store, today, focus, onOpen }: { store: Journals; today: Date; focus?: string; onOpen: (journal: string, day: string) => void }) {
  const todayKey = localDay(today);
  const weekStart = store.settings.weekStart;
  const [filter, setFilter] = useState<string>("all");
  const [mode, setMode] = useState<"month" | "year">("month");
  const [selected, setSelected] = useState(focus ?? todayKey);
  const [month, setMonth] = useState(() => {
    const d = dayToDate(focus ?? todayKey);
    return new Date(d.getFullYear(), d.getMonth(), 1);
  });

  const journalById = useMemo(() => new Map(store.journals.map((j) => [j.id, j])), [store.journals]);
  const chips = seriesList(store.journals);
  const pages = useMemo(
    () =>
      store.pages.filter((p) => {
        const j = journalById.get(p.data.journal);
        return j && (filter === "all" || seriesOf(j) === filter);
      }),
    [store.pages, journalById, filter],
  );
  const byDay = useMemo(() => {
    const m = new Map<string, Entry<Page>[]>();
    for (const p of pages) m.set(p.data.day, [...(m.get(p.data.day) ?? []), p]);
    return m;
  }, [pages]);

  const pick = (day: string) => {
    setSelected(day);
    const d = dayToDate(day);
    setMonth(new Date(d.getFullYear(), d.getMonth(), 1));
  };
  const shift = (n: number) =>
    mode === "month" ? setMonth(new Date(month.getFullYear(), month.getMonth() + n, 1)) : setMonth(new Date(month.getFullYear() + n, month.getMonth(), 1));

  const monthKey = localDay(month).slice(0, 7);
  const inMonth = pages.filter((p) => p.data.day.startsWith(monthKey));
  const stats = {
    days: new Set(inMonth.map((p) => p.data.day)).size,
    words: inMonth.reduce((n, p) => n + wordCount(p.data.body), 0),
    run: currentRun(byDay.keys(), today),
  };
  const yearKey = String(month.getFullYear());
  const yearDays = [...byDay.keys()].filter((d) => d.startsWith(yearKey));
  const memories = onThisDay(store.pages, today).slice(0, 3);
  const nameOf = (p: Entry<Page>) => {
    const j = journalById.get(p.data.journal)?.data;
    return j ? `${j.name || "Untitled"}${j.volume > 1 ? ` ${j.volume}` : ""}` : "";
  };

  return (
    <div className="mx-auto flex w-full max-w-[1160px] flex-1 flex-col gap-6 px-4 pt-6 pb-24 sm:px-10 md:pt-10 md:pb-14">
      <div className="flex flex-wrap items-center gap-3">
        <h1 className="mr-auto text-[26px] font-semibold tracking-[-0.02em] md:text-[30px]">{mode === "month" ? monthTitle(month) : yearKey}</h1>
        <div className="seg" role="group" aria-label="View">
          {(["month", "year"] as const).map((m) => (
            <button key={m} type="button" aria-pressed={mode === m} onClick={() => setMode(m)}>
              {m === "month" ? "Month" : "Year"}
            </button>
          ))}
        </div>
        <div className="flex gap-1.5">
          <ToolButton onClick={() => shift(-1)} aria-label={mode === "month" ? "Previous month" : "Previous year"} className="w-8 px-0">
            ‹
          </ToolButton>
          <ToolButton onClick={() => pick(todayKey)}>Today</ToolButton>
          <ToolButton onClick={() => shift(1)} aria-label={mode === "month" ? "Next month" : "Next year"} className="w-8 px-0">
            ›
          </ToolButton>
        </div>
      </div>

      {chips.length > 1 && (
        <div role="group" aria-label="Journal" className="-mx-4 flex gap-1.5 overflow-x-auto px-4 pb-1">
          {[{ key: "all", name: "All" }, ...chips].map((c) => (
            <button
              key={c.key}
              type="button"
              aria-pressed={filter === c.key}
              onClick={() => setFilter(c.key)}
              className={`h-8 shrink-0 border px-3 text-[13px] font-medium ${filter === c.key ? "border-ink bg-ink text-paper" : "border-hair bg-sheet hover:border-ink"}`}
            >
              {c.name}
            </button>
          ))}
        </div>
      )}

      <div className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_300px]">
        <div className="flex flex-col gap-5">
          {mode === "month" ? (
            <MonthGrid month={month} today={todayKey} selected={selected} byDay={byDay} weekStart={weekStart} onPick={pick} />
          ) : (
            <YearGrid year={month.getFullYear()} today={todayKey} byDay={byDay} weekStart={weekStart} onPick={(d) => (pick(d), setMode("month"))} />
          )}
          {mode === "year" && (
            <p className="font-mono text-[12px] text-muted">
              {yearDays.length} {yearDays.length === 1 ? "day" : "days"} written in {yearKey} · longest run {longestRun(yearDays)} days · pick a square to see that day
            </p>
          )}
          {mode === "month" && (
            <section aria-label={pageDate(selected)} className="flex flex-col gap-2">
              {(byDay.get(selected) ?? []).length === 0 ? (
                <p className="font-mono text-[12.5px] text-muted">{pageDate(selected)} · nothing written</p>
              ) : (
                (byDay.get(selected) ?? []).map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    onClick={() => onOpen(p.data.journal, p.data.day)}
                    className="flex flex-col gap-1 border border-ink bg-sheet px-4 py-3 text-left shadow-[3px_3px_0_var(--color-ink)] hover:-translate-y-px"
                  >
                    <span className="font-mono text-[12px] text-muted">
                      {pageDate(p.data.day)} · {nameOf(p)}
                    </span>
                    <span className="text-[14.5px] leading-[1.45]">{firstLine(p.data.body) || "Nothing written yet."}</span>
                  </button>
                ))
              )}
            </section>
          )}
        </div>

        <aside className="flex flex-col gap-5">
          {memories.length > 0 && <OnThisDay pages={memories} nameOf={nameOf} today={today} onOpen={onOpen} />}
          <section aria-label="This month" className="border border-ink bg-paper p-4">
            <h2 className="mb-3 text-[14px] font-semibold">{month.getFullYear() === today.getFullYear() && month.getMonth() === today.getMonth() ? `${MONTH_NAMES[month.getMonth()]} so far` : monthTitle(month)}</h2>
            <dl className="grid grid-cols-3 gap-2">
              {[
                [stats.days, "days written"],
                [stats.words.toLocaleString(), "words"],
                [stats.run, "day run"],
              ].map(([n, l]) => (
                <div key={String(l)} className="flex flex-col">
                  <dt className="order-2 font-mono text-[11.5px] text-muted">{l}</dt>
                  <dd className="text-[22px] font-semibold">{n}</dd>
                </div>
              ))}
            </dl>
            <p className="mt-3 font-mono text-[11.5px] leading-[1.5] text-muted">Counted on this device. Nothing about your writing leaves it unencrypted.</p>
          </section>
        </aside>
      </div>
    </div>
  );
}

function MonthGrid({
  month,
  today,
  selected,
  byDay,
  weekStart,
  onPick,
}: {
  month: Date;
  today: string;
  selected: string;
  byDay: Map<string, Entry<Page>[]>;
  weekStart: "monday" | "sunday";
  onPick: (day: string) => void;
}) {
  const days = monthGrid(month, weekStart);
  const key = localDay(month).slice(0, 7);
  return (
    <div role="grid" aria-label={monthTitle(month)} className="border border-ink bg-sheet">
      <div role="row" className="grid grid-cols-7 border-b border-ink font-mono text-[11.5px] text-muted">
        {(weekStart === "sunday" ? ["S", "M", "T", "W", "T", "F", "S"] : ["M", "T", "W", "T", "F", "S", "S"]).map((d, i) => (
          <span key={i} role="columnheader" className="py-1.5 text-center">
            {d}
          </span>
        ))}
      </div>
      <div className="grid grid-cols-7">
        {days.map((day, i) => {
          const written = (byDay.get(day) ?? []).length > 0;
          const out = !day.startsWith(key);
          return (
            <button
              key={day}
              type="button"
              role="gridcell"
              aria-selected={day === selected}
              aria-label={`${pageDate(day)}${written ? ", written" : ""}${day === today ? ", today" : ""}`}
              onClick={() => onPick(day)}
              className={`relative flex aspect-square flex-col items-start justify-between p-1.5 text-left sm:aspect-[5/4] sm:p-2 ${i % 7 ? "border-l border-hair" : ""} ${i >= 7 ? "border-t border-hair" : ""} ${
                day === selected ? "outline-2 -outline-offset-2 outline-ink" : "hover:bg-side"
              } ${out ? "text-muted opacity-60" : ""}`}
            >
              <span className={`text-[13px] font-medium ${day === today ? "bg-ink px-1 text-paper" : ""}`}>{dayToDate(day).getDate()}</span>
              {written && <span aria-hidden className="size-2 bg-ink sm:size-2.5" />}
            </button>
          );
        })}
      </div>
    </div>
  );
}

function YearGrid({
  year,
  today,
  byDay,
  weekStart,
  onPick,
}: {
  year: number;
  today: string;
  byDay: Map<string, Entry<Page>[]>;
  weekStart: "monday" | "sunday";
  onPick: (day: string) => void;
}) {
  return (
    <div className="grid grid-cols-2 gap-4 sm:grid-cols-3 lg:grid-cols-4">
      {MONTH_NAMES.map((name, m) => {
        const first = new Date(year, m, 1);
        const key = localDay(first).slice(0, 7);
        const cells = monthGrid(first, weekStart);
        const last = cells.reduce((at, d, i) => (d.startsWith(key) ? i : at), 0);
        return (
          <div key={name} className="border border-hair bg-sheet p-2.5">
            <p className="mb-1.5 text-[12.5px] font-semibold">{name}</p>
            <div className="grid grid-cols-7 gap-[3px]">
              {cells.slice(0, Math.ceil((last + 1) / 7) * 7).map((day) =>
                day.startsWith(key) ? (
                  <button
                    key={day}
                    type="button"
                    aria-label={`${pageDate(day)}${byDay.has(day) ? ", written" : ""}`}
                    onClick={() => onPick(day)}
                    className={`aspect-square border ${byDay.has(day) ? "border-ink bg-ink" : "border-hair"} ${day === today ? "outline-1 outline-offset-1 outline-ink" : ""}`}
                  />
                ) : (
                  <span key={day} />
                ),
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
}

export function OnThisDay({ pages, nameOf, today, onOpen }: { pages: Entry<Page>[]; nameOf: (p: Entry<Page>) => string; today: Date; onOpen: (journal: string, day: string) => void }) {
  return (
    <section aria-labelledby="otd-h" className="flex flex-col gap-2.5 border border-ink bg-paper p-4 shadow-[3px_3px_0_var(--color-ink)]">
      <h2 id="otd-h" className="text-[14px] font-semibold">
        On this day <span className="font-mono text-[11.5px] font-normal text-muted">{dayToDate(localDay(today)).getDate()} {MONTH_NAMES[today.getMonth()]} in past years</span>
      </h2>
      {pages.map((p) => (
        <button key={p.id} type="button" onClick={() => onOpen(p.data.journal, p.data.day)} className="flex flex-col gap-1 border-t border-hair pt-2.5 text-left hover:bg-side">
          <span className="font-mono text-[11.5px] text-muted">
            {p.data.day.slice(0, 4)} · {nameOf(p)}
          </span>
          <span className={`ink-${p.data.pen ?? "fountain"} text-[15px] leading-[1.45]`}>{firstLine(p.data.body, 110)}</span>
        </button>
      ))}
    </section>
  );
}
