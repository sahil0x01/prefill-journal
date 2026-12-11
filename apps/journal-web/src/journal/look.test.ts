import assert from "node:assert/strict";
import { test } from "node:test";
import { countHint, deskHeading, fillPercent, isoWeek, lastWritten, localDay, plateLine, usage, usedLine } from "./look.ts";

test("desk heading uses ISO weeks", () => {
  assert.deepEqual(deskHeading(new Date(2026, 11, 11)), { kicker: "Friday · week 50", title: "11 December" });
  assert.equal(isoWeek(new Date(2021, 0, 1)), 53); // Friday 1 Jan 2021 is in week 53 of 2020
  assert.equal(isoWeek(new Date(2024, 11, 30)), 1); // Monday 30 Dec 2024 is week 1 of 2025
});

test("local day is the calendar date, not UTC", () => {
  assert.equal(localDay(new Date(2026, 0, 5, 23, 59)), "2026-01-05");
});

test("last written reads the short way", () => {
  const today = new Date(2026, 11, 11, 15);
  assert.equal(lastWritten(null, today), "not started");
  assert.equal(lastWritten("2026-12-11", today), "today");
  assert.equal(lastWritten("2026-12-10", today), "yesterday");
  assert.equal(lastWritten("2026-12-07", today), "Mon");
  assert.equal(lastWritten("2026-11-30", today), "Nov 30");
  assert.equal(lastWritten("2025-11-30", today), "Nov 30, 2025");
});

test("usage counts each day once", () => {
  const pages = [
    { data: { journal: "a", day: "2026-12-01" } },
    { data: { journal: "a", day: "2026-12-01" } },
    { data: { journal: "a", day: "2026-12-09" } },
    { data: { journal: "b", day: "2026-12-10" } },
  ];
  assert.deepEqual(usage("a", pages), { used: 2, last: "2026-12-09" });
  assert.deepEqual(usage("c", pages), { used: 0, last: null });
});

test("plate line and fill", () => {
  assert.equal(plateLine({ volume: 2, size: "a5", paper: "lined", pages: 192 }), "Vol. 2 · A5 · lined");
  assert.equal(plateLine({ volume: 1, size: "square", paper: "dots", pages: 0 }), "Square · Endless");
  assert.equal(usedLine(86, 192), "86 of 192 pages");
  assert.equal(usedLine(1, 0), "1 page");
  assert.equal(fillPercent(300, 240), 100);
  assert.equal(fillPercent(48, 192), 25);
  assert.match(countHint(192), /About 6 months/);
});

test("page days put today last only when it can be written", async () => {
  const { pageDays, pageDate, wordCount, promptFor } = await import("./look.ts");
  assert.deepEqual(pageDays(["2026-12-10", "2026-12-01"], "2026-12-11", true), ["2026-12-01", "2026-12-10", "2026-12-11"]);
  assert.deepEqual(pageDays(["2026-12-11"], "2026-12-11", true), ["2026-12-11"]);
  assert.deepEqual(pageDays(["2026-12-10"], "2026-12-11", false), ["2026-12-10"]);
  assert.equal(pageDate("2026-12-11"), "Fri 11 Dec");
  assert.equal(wordCount("  the first   frost\non the car "), 6);
  assert.equal(wordCount(" \n "), 0);
  assert.equal(promptFor("2026-12-11"), promptFor("2026-12-11"));
});
