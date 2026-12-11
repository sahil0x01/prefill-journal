import { useEffect, useId, useState, type FormEvent, type ReactNode } from "react";
import { Book } from "../journal/Book";
import { COVER_LABEL, PAPER_LABEL, PREVIEW_SIZE, SIZE_LABEL, countHint, countLabel } from "../journal/look";
import { COVERS, PAGE_COUNTS, PAPERS, SIZES, type Journal, type PageCount } from "../journal/types";
import { Kbd, ToolButton } from "../ui";

export type JournalPick = Pick<Journal, "name" | "cover" | "size" | "paper" | "pages" | "band" | "ribbon" | "prompts" | "colour">;

/**
 * Make a journal, or change one already on the desk. A live preview of the closed book on
 * the left, the choices on the right. Esc goes back to the desk.
 */
export function JournalForm({
  start,
  editing = false,
  used = 0,
  onSave,
  onCancel,
  onDelete,
}: {
  start: JournalPick;
  editing?: boolean;
  /** Pages already written, so a journal can't be made smaller than what is in it. */
  used?: number;
  onSave: (pick: JournalPick) => void;
  onCancel: () => void;
  onDelete?: () => void;
}) {
  const [j, setJ] = useState<JournalPick>(start);
  const [confirming, setConfirming] = useState(false);
  const set = (patch: Partial<JournalPick>) => setJ((x) => ({ ...x, ...patch }));
  const nameId = useId();

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && !e.defaultPrevented && onCancel();
    addEventListener("keydown", onKey);
    return () => removeEventListener("keydown", onKey);
  }, [onCancel]);

  const [w, h] = PREVIEW_SIZE[j.size];
  const sub = [SIZE_LABEL[j.size], PAPER_LABEL[j.paper].toLowerCase(), countLabel(j.pages).toLowerCase()].join(" · ");
  const summary = [COVER_LABEL[j.cover], SIZE_LABEL[j.size], PAPER_LABEL[j.paper], countLabel(j.pages)].join(" · ");
  const name = j.name.trim();

  function submit(e: FormEvent) {
    e.preventDefault();
    if (name) onSave({ ...j, name });
  }

  return (
    <div className="flex min-h-dvh flex-col lg:flex-row">
      <section aria-label="Preview" className="desk flex min-w-0 flex-1 flex-col items-center justify-center gap-7 border-b border-ink px-6 pt-10 pb-12 lg:border-r lg:border-b-0 lg:p-10">
        <Book journal={j} width={w} height={h} sub={sub} large label={`${COVER_LABEL[j.cover]} cover, ${SIZE_LABEL[j.size]}, ${countLabel(j.pages)}`} />
        <p className="mt-3 text-center font-mono text-[12.5px] text-muted">{summary}</p>
      </section>

      <form onSubmit={submit} aria-labelledby="nj-h" className="flex flex-col gap-6 bg-paper px-6 py-8 lg:w-[520px] lg:flex-none lg:px-10 lg:py-9">
        <div className="flex items-center justify-between">
          <h1 id="nj-h" className="text-[22px] font-semibold tracking-[-0.015em]">
            {editing ? "Journal details" : "New journal"}
          </h1>
          <ToolButton type="button" onClick={onCancel} className="h-[30px] text-[12.5px]">
            Cancel <Kbd>Esc</Kbd>
          </ToolButton>
        </div>

        <label htmlFor={nameId} className="flex flex-col gap-2 text-[13px] font-semibold">
          Name plate
          <input
            id={nameId}
            value={j.name}
            onChange={(e) => set({ name: e.target.value })}
            maxLength={40}
            autoFocus={!editing}
            aria-describedby={`${nameId}-hint`}
            placeholder="Daily"
            className="h-9 border border-ink bg-sheet px-2.5 text-[14px] font-normal outline-none placeholder:text-muted/70"
          />
          <span id={`${nameId}-hint`} className="text-[12.5px] font-normal text-muted">
            Encrypted like everything else. Only you see it.
          </span>
        </label>

        <Choice legend="Cover">
          <div className="grid grid-cols-5 gap-2">
            {COVERS.map((c) => (
              <button type="button" key={c} className="opt" aria-pressed={j.cover === c} onClick={() => set({ cover: c })}>
                <span aria-hidden className={`block h-[58px] w-[44px] border border-ink cover-${c}`} />
                {COVER_LABEL[c]}
              </button>
            ))}
          </div>
        </Choice>

        <Choice legend="Size">
          <div className="seg self-start" role="group" aria-label="Size">
            {SIZES.map((s) => (
              <button type="button" key={s} aria-pressed={j.size === s} onClick={() => set({ size: s })}>
                {SIZE_LABEL[s]}
              </button>
            ))}
          </div>
        </Choice>

        <Choice legend="Paper">
          <div className="grid grid-cols-4 gap-2">
            {PAPERS.map((p) => (
              <button type="button" key={p} className="opt" aria-pressed={j.paper === p} onClick={() => set({ paper: p })}>
                <span aria-hidden className={`block h-10 w-[60px] max-w-full border border-ink paper-${p}`} />
                {PAPER_LABEL[p]}
              </button>
            ))}
          </div>
        </Choice>

        <Choice legend="Pages">
          <div className="seg self-start" role="group" aria-label="Pages">
            {PAGE_COUNTS.map((n: PageCount) => (
              <button type="button" key={n} aria-pressed={j.pages === n} disabled={n !== 0 && n < used} onClick={() => set({ pages: n })}>
                {n ? n : "Endless"}
              </button>
            ))}
          </div>
          <p className="text-[12.5px] leading-[1.5] text-muted">
            {countHint(j.pages)}
            {editing && used > 0 && ` ${used} ${used === 1 ? "page is" : "pages are"} already written, so it can't be smaller than that.`}
          </p>
        </Choice>

        <Choice legend="Extras">
          <div className="flex flex-wrap gap-2">
            <Toggle on={j.band} onClick={() => set({ band: !j.band })}>
              Elastic band
            </Toggle>
            <Toggle on={j.ribbon} onClick={() => set({ ribbon: !j.ribbon })}>
              Ribbon
            </Toggle>
            <Toggle on={j.prompts} onClick={() => set({ prompts: !j.prompts })}>
              Daily prompts
            </Toggle>
            <Toggle on={j.colour} onClick={() => set({ colour: !j.colour })}>
              Colour photos
            </Toggle>
          </div>
        </Choice>

        <div className="mt-auto flex flex-col gap-4 pt-2">
          <ToolButton primary type="submit" disabled={!name} className="h-11 w-full text-[14px]">
            {editing ? "Save changes" : "Put it on the desk"}
          </ToolButton>
          {editing && onDelete && !confirming && (
            <button type="button" onClick={() => setConfirming(true)} className="self-start text-[13px] underline decoration-hair decoration-2 underline-offset-4 hover:decoration-ink">
              Delete this journal
            </button>
          )}
          {editing && onDelete && confirming && (
            <div role="alert" className="flex flex-col gap-3 border border-ink bg-side px-3.5 py-3 text-[13px] leading-[1.5]">
              <p>
                Delete <strong>{start.name || "this journal"}</strong>
                {used > 0 ? ` and its ${used} ${used === 1 ? "page" : "pages"}` : ""} from every device? This can't be undone.
              </p>
              <div className="flex gap-2">
                <ToolButton primary type="button" onClick={onDelete}>
                  Delete it
                </ToolButton>
                <ToolButton type="button" onClick={() => setConfirming(false)}>
                  Keep it
                </ToolButton>
              </div>
            </div>
          )}
        </div>
      </form>
    </div>
  );
}

function Choice({ legend, children }: { legend: string; children: ReactNode }) {
  return (
    <fieldset className="flex flex-col gap-2.5">
      <legend className="mb-2.5 text-[13px] font-semibold">{legend}</legend>
      {children}
    </fieldset>
  );
}

function Toggle({ on, onClick, children }: { on: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button type="button" className="opt flex-row" aria-pressed={on} onClick={onClick}>
      {children}
    </button>
  );
}
