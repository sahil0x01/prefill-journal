import type { ReactNode } from "react";
import { Kbd, Logo, ToolButton } from "../ui";

export type Tab = "desk" | "calendar" | "search" | "settings";

const LABEL: Record<Tab, string> = { desk: "Desk", calendar: "Calendar", search: "Search", settings: "Settings" };

/** Pixel icons for the four places, 1px strokes on a 14px grid like the rest of the suite. */
const ICON: Record<Tab, string> = {
  desk: "M1 3h12v1H1zM2 4h1v8H2zM11 4h1v8h-1zM4 1h6v2H4z",
  calendar: "M1 2h12v11H1zM2 5v7h10V5zM3 0h2v3H3zM9 0h2v3H9zM4 7h2v2H4zM8 7h2v2H8z",
  search: "M4 1h4v1H4zM3 2h1v1H3zM8 2h1v1H8zM2 3h1v4H2zM9 3h1v4H9zM3 7h1v1H3zM8 7h1v1H8zM4 8h4v1H4zM9 9h1v1H9zM10 10h1v1h-1zM11 11h1v1h-1zM12 12h1v1h-1z",
  settings: "M6 0h2v2h2v1h1v1h2v2h-1v2h1v2h-2v1h-1v1H8v2H6v-2H4v-1H3v-1H1V8h1V6H1V4h2V3h1V2h2zM6 5v4h2V5z",
};

export function TabIcon({ tab, size = 14 }: { tab: Tab; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 14 14" aria-hidden shape-rendering="crispEdges">
      <path d={ICON[tab]} fill="currentColor" fillRule="evenodd" />
    </svg>
  );
}

/**
 * The top bar on a computer or a tablet: the logo, the places, and the page's own buttons.
 * On a phone it keeps only the logo and the page's buttons; the places move to the bottom bar.
 */
export function TopBar({ tab, onTab, children, note }: { tab: Tab; onTab: (t: Tab) => void; children?: ReactNode; note?: ReactNode }) {
  return (
    <header className="sticky top-0 z-20 flex min-h-[52px] flex-wrap items-center gap-3 border-b border-ink bg-paper px-4 py-2 pt-[max(8px,env(safe-area-inset-top))] sm:px-7">
      <Logo />
      {note}
      <nav aria-label="Journal" className="ml-3 hidden items-center gap-1 md:flex">
        {(["desk", "calendar"] as const).map((t) => (
          <button
            key={t}
            type="button"
            aria-current={tab === t ? "page" : undefined}
            onClick={() => onTab(t)}
            className={`h-8 px-2.5 text-[13.5px] font-medium ${tab === t ? "bg-ink text-paper" : "hover:bg-side"}`}
          >
            {LABEL[t]}
          </button>
        ))}
        <button type="button" onClick={() => onTab("search")} className="ml-1 flex h-8 items-center gap-2 border border-hair bg-sheet px-2.5 text-[13px] text-muted hover:border-ink">
          <TabIcon tab="search" size={12} /> Search <Kbd>Ctrl K</Kbd>
        </button>
      </nav>
      <div className="ml-auto flex flex-wrap items-center gap-2.5">
        {children}
        <ToolButton onClick={() => onTab("settings")} aria-label="Settings" className="hidden md:inline-flex">
          <TabIcon tab="settings" />
        </ToolButton>
      </div>
    </header>
  );
}

/** On a phone the places sit at the bottom, where the thumb is. */
export function BottomBar({ tab, onTab }: { tab: Tab; onTab: (t: Tab) => void }) {
  return (
    <nav
      aria-label="Journal"
      className="fixed inset-x-0 bottom-0 z-30 grid grid-cols-4 border-t border-ink bg-paper pb-[env(safe-area-inset-bottom)] md:hidden"
    >
      {(Object.keys(LABEL) as Tab[]).map((t) => (
        <button
          key={t}
          type="button"
          aria-current={tab === t ? "page" : undefined}
          onClick={() => onTab(t)}
          className={`flex h-14 flex-col items-center justify-center gap-1 text-[11.5px] font-medium ${tab === t ? "bg-ink text-paper" : ""}`}
        >
          <TabIcon tab={t} size={16} />
          {LABEL[t]}
        </button>
      ))}
    </nav>
  );
}
