import assert from "node:assert/strict";
import { test } from "node:test";
import { crc32, dayFromName, doodleSvg, importBody, pageMarkdown, printFileName, safeName, zip } from "./transfer.ts";
import type { FileRec, Page } from "./types.ts";

test("crc32 matches the standard check value", () => {
  assert.equal(crc32(new TextEncoder().encode("123456789")), 0xcbf43926);
});

test("a zip has its files, a directory and an end record", () => {
  const data = new TextEncoder().encode("hello");
  const z = zip([{ name: "a/b.md", data, date: new Date(2026, 11, 11, 9, 30) }]);
  const v = new DataView(z.buffer);
  assert.equal(v.getUint32(0, true), 0x04034b50);
  assert.equal(new TextDecoder().decode(z.subarray(30, 36)), "a/b.md");
  assert.equal(new TextDecoder().decode(z.subarray(36, 41)), "hello");
  const end = z.length - 22;
  assert.equal(v.getUint32(end, true), 0x06054b50);
  assert.equal(v.getUint16(end + 10, true), 1);
  const dir = v.getUint32(end + 16, true);
  assert.equal(v.getUint32(dir, true), 0x02014b50);
  assert.equal(v.getUint32(dir + 16, true), crc32(data));
});

test("names are safe on every system", () => {
  assert.equal(safeName('Trip: "Goa/Kerala"'), "Trip Goa Kerala");
  assert.equal(safeName("..."), "Untitled");
});

const page = (p: Partial<Page>): Page => ({ type: "page", journal: "j", day: "2026-12-11", body: "", created: 1, updated: 1, ...p });
const photo: FileRec = { type: "file", name: "IMG 2041.JPG", mime: "image/jpeg", size: 3, data: "", created: 1 };

test("a day becomes Markdown with its prints beside it", () => {
  const md = pageMarkdown(
    [page({ body: "First frost.", prints: [{ file: "f", style: "instant", stick: "tape", x: 0, y: 0, tilt: 0, caption: "the [car]" }], doodle: [{ w: 2, pts: [0, 0] }] })],
    new Map([["f", photo]]),
  );
  assert.equal(md, "# Friday 11 December 2026\n\nFirst frost.\n\n![the car](files/2026-12-11-1-IMG-2041.jpg)\n\n![Doodle](files/2026-12-11-doodle.svg)\n");
  assert.equal(printFileName("2026-12-11", 1, photo), "files/2026-12-11-1-IMG-2041.jpg");
  assert.match(doodleSvg([{ w: 2, pts: [0.5, 10] }]), /<path d="M300 10h0.01"/);
});

test("imported files are dated by their names", () => {
  assert.equal(dayFromName("2026-12-11.md"), "2026-12-11");
  assert.equal(dayFromName("journal_20240229.txt"), "2024-02-29");
  assert.equal(dayFromName("2023-02-29.md"), null);
  assert.equal(dayFromName("notes.md"), null);
  assert.equal(importBody("# Friday 11 December 2026\n\nFirst frost.\n"), "First frost.");
  assert.equal(importBody("# Groceries\nmilk"), "# Groceries\nmilk");
});
