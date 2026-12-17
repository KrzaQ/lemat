// Run with `make test`.

import { test } from "node:test";
import assert from "node:assert/strict";

import { boardLabel, boardName, compactText, contextNow, limitNow, limitText, limitTitle, metaLine, parseLeft, plural, seconds, tokens, when, workSummary } from "./words.js";

const tool = (n) => plural(n, "narzędzie", "narzędzia", "narzędzi");

test("Polish plural forms", () => {
  assert.deepEqual(
    [1, 2, 4, 5, 11, 12, 14, 21, 22, 25, 112].map(tool),
    [
      "narzędzie", "narzędzia", "narzędzia", "narzędzi", "narzędzi", "narzędzi",
      "narzędzi", "narzędzi", "narzędzia", "narzędzi", "narzędzi",
    ],
  );
});

test("times and tokens stay short", () => {
  assert.equal(seconds(4.4), "4 s");
  assert.equal(seconds(75), "1 min 15 s");
  assert.equal(tokens(950), "950");
  assert.equal(tokens(41000), "41k");
  assert.equal(tokens(1234), "1,2k");
  assert.equal(tokens(1_249_200), "1,2 mln");
  assert.equal(tokens(1_000_000), "1 mln");
});

test("the meta line names who answered", () => {
  const work = { steps: [{}], seconds: 5 };
  assert.equal(metaLine("claude · opus", work), "claude · opus · 1 narzędzie · 5 s");
  assert.equal(metaLine(undefined, work), "1 narzędzie · 5 s");
  assert.equal(metaLine("pi · local/qwen", null), "pi · local/qwen");
});

test("work summary", () => {
  const work = { steps: [{}, {}, {}], seconds: 12.2, input: 41000, output: 1200 };
  assert.equal(workSummary(work), "3 narzędzia · 12 s · przeczytane 41k · napisane 1,2k");
  const big = { steps: [{}], thinking: "hm", seconds: 70, context: 219686, window: 1000000, input: 1249200, output: 8200 };
  assert.equal(
    workSummary(big),
    "1 narzędzie · 1 min 10 s · kontekst 220k z 1 mln · przeczytane 1,2 mln · napisane 8,2k",
  );
  assert.equal(workSummary({ thinking: "hm", seconds: 2 }), "myślenie · 2 s");
  assert.equal(workSummary({}, true), "Pracuje…");
});

test("when a conversation was used", () => {
  const at = (...parts) => new Date(...parts).getTime();
  const now = at(2026, 10, 22, 18, 0);
  const s = (...parts) => at(...parts) / 1000;
  assert.equal(when(s(2026, 10, 22, 17, 59, 30), now), "przed chwilą");
  assert.equal(when(s(2026, 10, 22, 17, 55), now), "5 min temu");
  assert.equal(when(s(2026, 10, 22, 16, 0), now), "2 godz. temu");
  assert.equal(when(s(2026, 10, 22, 9, 5), now), "dziś, 9:05");
  assert.equal(when(s(2026, 10, 21, 16, 29), now), "wczoraj, 16:29");
  assert.equal(when(s(2026, 10, 3, 8, 0), now), "3.11, 8:00");
  assert.equal(when(s(2025, 0, 2, 8, 0), now), "2.01.2025, 8:00");
});

test("the line above the board names its file", () => {
  assert.equal(boardLabel("server:/notes/lemat/granica.md", false), "Tablica: granica.md");
  assert.equal(boardLabel("/notes/1795.md", true), "Tablica tej rozmowy: jeszcze pusta");
  assert.equal(boardLabel(null, false), "");
});

test("subagent steps count apart", () => {
  const work = {
    steps: [
      { name: "Agent", steps: [{ name: "Bash" }, { name: "Read", steps: [{ name: "Grep" }] }] },
      { name: "board_step" },
    ],
  };
  assert.equal(workSummary(work), "2 narzędzia · sub-agent: 3 kroki");
});

test("plan limits as they stand now", () => {
  assert.equal(parseLeft("4h20m"), 4 * 3600 + 20 * 60);
  assert.equal(parseLeft("3d4h"), 3 * 86400 + 4 * 3600);
  assert.equal(parseLeft("12m"), 720);
  // Reported at 1000 with 4h20m left, seen an hour later: 1h40m of the
  // 5 hours gone, so 14% now lands at 42%.
  const five = { name: "5h", used: 0.14, left: "4h20m" };
  const later = limitNow(five, 1000, 1000 + 3600);
  assert.equal(limitText(later), "14→42%");
  assert.equal(limitTitle(later), "Claude, okno 5 godzin: zużyte 14%, w tym tempie 42% przy resecie za 3h20m.");
  assert.equal(later.level, "");
  const soon = limitNow({ name: "5h", used: 0.5, left: "4h" }, 0, 0);
  assert.equal(soon.pace, 250);
  assert.equal(soon.level, "high");
  assert.equal(limitNow(five, 1000, 1000 + 5 * 3600), null);
  assert.equal(limitNow({ name: "7d", used: 0.02, left: "6d20h" }, 0, 0).name, "7d");
});

test("a board's name on its tab", () => {
  assert.equal(boardName("lemat/topologia_kolokwium_1_definicje.md"), "topologia kolokwium 1 definicje");
  assert.equal(boardName("lemat/1797376580.md"), "nowa tablica");
  assert.equal(boardName("granica.md"), "granica");
});

test("how full the context is", () => {
  const full = contextNow({ context: 219686, window: 1000000 });
  assert.equal(full.text, "22%");
  assert.equal(full.title, "Kontekst rozmowy: 220k z 1 mln tokenów.");
  assert.equal(full.level, "");
  assert.equal(contextNow({ context: 950000, window: 1000000 }).level, "high");
  assert.equal(contextNow({ context: 10 }), null);
});

test("a compaction in the conversation", () => {
  assert.equal(compactText({ before: 88589, after: 3707 }), "Kontekst skompaktowany: 88,6k → 3,7k");
});

test("the work line says when the connection dropped", () => {
  assert.equal(
    workSummary({ steps: [{}], seconds: 3, reconnecting: 2 }, true),
    "Połączenie zerwane, łączę ponownie (próba 2)… 1 narzędzie · 3 s",
  );
});
