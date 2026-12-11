import { useEffect, useMemo, useRef, useState } from "react";
import { matches, pageDate, parseDay, searchTerms, snippet } from "../journal/look";
import type { Journals } from "../journal/store";
import type { Entry, Page } from "../journal/types";
import { Kbd } from "../ui";
import { seriesList, seriesOf } from "./Calendar";

const MAX = 60;

/**
 * Search every page on this device. Pages are decrypted here already, so the words never
 * leave it. A date typed in ("march 3", "last friday") offers to go to that day.
 */
export function Search({ store, today, onOpen, onGoto, onClose }: { store: Journals; today: Date; onOpen: (journal: string, day: string) => void; onGoto: (day: string) => void; onClose: () => void }) {
  const [q, setQ] = useState("");
  const [series, setSeries] = useState("all");
  const [active, setActive] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLUListElement>(null);

  useEffect(() => input.current?.focus(), []);

  const journals = useMemo(() => new Map(store.journals.map((j) => [j.id, j])), [store.journals]);
  const terms = searchTerms(q);
  const day = parseDay(q, today);
  const hits = useMemo(() => {
    if (!terms.length) return [];
    const out: Entry<Page>[] = [];
    for (const p of store.pages) {
      const j = journals.get(p.data.journal);
      if (!j || (series !== "all" && seriesOf(j) !== series)) continue;
      if (matches(p.data.body, terms)) out.push(p);
    }
    return out.sort((a, b) => (a.data.day < b.data.day ? 1 : -1));
    // terms is derived from q
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [q, series, store.pages, journals]);

  type Row = { key: string; run: () => void; view: React.ReactNode };
  const rows: Row[] = [];
  if (day)
    rows.push({
      key: "goto",
      run: () => onGoto(day),
      view: (
        <span className="flex flex-col gap-0.5">
          <span className="font-mono text-[11.5px] text-muted">Go to</span>
          <span className="text-[14.5px] font-medium">
            {pageDate(day)} {day.slice(0, 4)}
          </span>
        </span>
      ),
    });
  for (const p of hits.slice(0, MAX)) {
    const j = journals.get(p.data.journal)?.data;
    rows.push({
      key: p.id,
      run: () => onOpen(p.data.journal, p.data.day),
      view: (
        <span className="flex flex-col gap-0.5">
          <span className="font-mono text-[11.5px] text-muted">
            {j ? `${j.name || "Untitled"}${j.volume > 1 ? ` ${j.volume}` : ""}` : ""} · {pageDate(p.data.day)} {p.data.day.slice(0, 4)}
          </span>
          <span className="text-[14px] leading-[1.45]">
            {snippet(p.data.body, terms).map((s, i) => (s.hit ? <mark key={i} className="bg-ink px-px text-paper">{s.text}</mark> : <span key={i}>{s.text}</span>))}
          </span>
        </span>
      ),
    });
  }
  const at = Math.min(active, Math.max(rows.length - 1, 0));

  useEffect(() => {
    list.current?.querySelector(`[data-i="${at}"]`)?.scrollIntoView({ block: "nearest" });
  }, [at]);

  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") return (e.preventDefault(), onClose());
    if (e.key === "ArrowDown") setActive(Math.min(at + 1, rows.length - 1));
    else if (e.key === "ArrowUp") setActive(Math.max(at - 1, 0));
    else if (e.key === "Enter" && rows[at]) rows[at].run();
    else return;
    e.preventDefault();
  };

  const chips = seriesList(store.journals);
  return (
    <div className="fixed inset-0 z-40 flex items-start justify-center bg-ink/30 md:p-6 md:pt-[12vh]" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div role="dialog" aria-modal="true" aria-label="Search journals" className="flex h-full w-full flex-col bg-paper md:h-auto md:max-h-[70vh] md:max-w-[620px] md:border md:border-ink md:shadow-[4px_4px_0_var(--color-ink)]">
        <div className="flex items-center gap-2 border-b border-ink px-4 pt-[max(12px,env(safe-area-inset-top))] pb-3">
          <input
            ref={input}
            value={q}
            onChange={(e) => (setQ(e.target.value), setActive(0))}
            onKeyDown={onKey}
            role="combobox"
            aria-expanded={rows.length > 0}
            aria-controls="search-results"
            aria-activedescendant={rows[at] ? `sr-${at}` : undefined}
            aria-label="Search journals"
            placeholder="Search journals, or a date like march 3"
            className="h-10 min-w-0 flex-1 border border-ink bg-sheet px-3 text-[15px] outline-none"
            enterKeyHint="search"
          />
          <button type="button" onClick={onClose} className="h-10 px-2 text-[14px] font-medium underline md:hidden">
            Cancel
          </button>
          <span className="hidden md:inline">
            <Kbd>Esc</Kbd>
          </span>
        </div>
        {chips.length > 1 && (
          <div className="flex gap-1.5 overflow-x-auto border-b border-hair px-4 py-2">
            {[{ key: "all", name: "Any journal" }, ...chips].map((c) => (
              <button
                key={c.key}
                type="button"
                aria-pressed={series === c.key}
                onClick={() => setSeries(c.key)}
                className={`h-7 shrink-0 border px-2.5 text-[12.5px] font-medium ${series === c.key ? "border-ink bg-ink text-paper" : "border-hair bg-sheet"}`}
              >
                {c.name}
              </button>
            ))}
          </div>
        )}
        <ul ref={list} id="search-results" role="listbox" aria-label="Results" className="flex-1 overflow-y-auto">
          {rows.map((r, i) => (
            <li
              key={r.key}
              id={`sr-${i}`}
              data-i={i}
              role="option"
              aria-selected={i === at}
              onMouseMove={() => setActive(i)}
              onClick={r.run}
              className={`cursor-pointer border-b border-hair px-4 py-3 ${i === at ? "bg-side" : ""}`}
            >
              {r.view}
            </li>
          ))}
        </ul>
        <p className="border-t border-hair px-4 py-2 pb-[max(8px,env(safe-area-inset-bottom))] font-mono text-[11.5px] text-muted">
          {terms.length
            ? `${hits.length} ${hits.length === 1 ? "page" : "pages"}${hits.length > MAX ? `, showing the newest ${MAX}` : ""} · searched on this device`
            : "Searched on this device. Your words never leave it."}
        </p>
      </div>
    </div>
  );
}
