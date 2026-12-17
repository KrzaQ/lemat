// Short Polish labels for the conversation. Pure, so that node can test
// them.

// Polish has three plural forms: 1 narzędzie, 2–4 narzędzia, 5 narzędzi
// (but 22 narzędzia, 12 narzędzi).
export function plural(n, one, few, many) {
  if (n === 1) return one;
  const tens = n % 100;
  const units = n % 10;
  if (units >= 2 && units <= 4 && (tens < 12 || tens > 14)) return few;
  return many;
}

export function seconds(s) {
  if (s < 60) return `${Math.round(s)} s`;
  return `${Math.floor(s / 60)} min ${Math.round(s % 60)} s`;
}

// A token count in short Polish form: "950", "41k", "8,2k", "1,2 mln".
export function tokens(n) {
  const short = (x) => (x >= 100 ? `${Math.round(x)}` : x.toFixed(1).replace(".0", "").replace(".", ","));
  if (n >= 1_000_000) return `${short(n / 1_000_000)} mln`;
  if (n >= 1000) return `${short(n / 1000)}k`;
  return `${n}`;
}

// When a conversation was last used, in short words: "5 min temu",
// "2 godz. temu", "wczoraj, 16:29". `time` is in seconds, `now` in ms.
export function when(time, now = Date.now()) {
  const date = new Date(time * 1000);
  const today = new Date(now);
  const minutes = Math.floor((now - time * 1000) / 60000);
  if (minutes < 1) return "przed chwilą";
  if (minutes < 60) return `${minutes} min temu`;
  if (minutes < 6 * 60) return `${Math.floor(minutes / 60)} godz. temu`;
  const two = (n) => String(n).padStart(2, "0");
  const clock = `${date.getHours()}:${two(date.getMinutes())}`;
  const midnight = (d) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((midnight(today) - midnight(date)) / 86400000);
  if (days === 0) return `dziś, ${clock}`;
  if (days === 1) return `wczoraj, ${clock}`;
  const day = `${date.getDate()}.${two(date.getMonth() + 1)}`;
  const year = date.getFullYear() === today.getFullYear() ? "" : `.${date.getFullYear()}`;
  return `${day}${year}, ${clock}`;
}

// The line above the board: which file it is. `path` is the board's place,
// "server:/notes/lemat/limit.md" for a remote one. A board that does not
// exist yet is the new board of this conversation.
export function boardLabel(path, missing) {
  if (!path) return "";
  if (missing) return "Tablica tej rozmowy: jeszcze pusta";
  return `Tablica: ${path.split("/").pop()}`;
}

// A board's name on its tab: the file's name in words. A new
// conversation's board is named by its id, which says nothing.
export function boardName(path) {
  const stem = path.split("/").pop().replace(/\.md$/, "");
  if (/^\d+(-\d+)?$/.test(stem)) return "nowa tablica";
  return stem.replaceAll("_", " ");
}

// The line above an answer: who answered, then the work.
export function metaLine(by, work) {
  return [by, work ? workSummary(work) : ""].filter(Boolean).join(" · ");
}

// The steps of the subagents a step started, at any depth.
function innerSteps(step) {
  return (step.steps ?? []).reduce((n, inner) => n + 1 + innerSteps(inner), 0);
}

// One line about the agent's work: "3 narzędzia · 12 s · kontekst 220k
// z 1 mln · przeczytane 1,2 mln · napisane 8,2k". The context says how
// close the conversation is to its limit. "Przeczytane" adds up every
// model call: each one reads the whole context again, mostly from cache.
export function workSummary(work, running = false) {
  const parts = [];
  const steps = work.steps?.length ?? 0;
  if (steps) parts.push(`${steps} ${plural(steps, "narzędzie", "narzędzia", "narzędzi")}`);
  else if (work.thinking) parts.push("myślenie");
  const inner = (work.steps ?? []).reduce((n, step) => n + innerSteps(step), 0);
  if (inner) parts.push(`sub-agent: ${inner} ${plural(inner, "krok", "kroki", "kroków")}`);
  if (work.seconds != null) parts.push(seconds(work.seconds));
  if (work.context) {
    const limit = work.window ? ` z ${tokens(work.window)}` : "";
    parts.push(`kontekst ${tokens(work.context)}${limit}`);
  }
  if (work.input) parts.push(`przeczytane ${tokens(work.input)}`);
  if (work.output) parts.push(`napisane ${tokens(work.output)}`);
  const text = parts.join(" · ");
  // The connection to a remote engine dropped: the engine goes on there,
  // and Lemat connects again.
  if (running && work.reconnecting) {
    return `Połączenie zerwane, łączę ponownie (próba ${work.reconnecting})… ${text}`.trim();
  }
  return running ? `Pracuje… ${text}`.trim() : text;
}

// Claude's plan limits: the five-hour and the seven-day window.
const WINDOW = { "5h": 5 * 3600, "7d": 7 * 86400 };
const LIMIT_NAME = { "5h": "5h", "7d": "7d" };
const LIMIT_LONG = { "5h": "5 godzin", "7d": "7 dni" };

// "4h20m", "12m", "3d4h" (Lejce's `left`) in seconds.
export function parseLeft(text) {
  const units = { d: 86400, h: 3600, m: 60 };
  let seconds = 0;
  for (const [, n, unit] of String(text).matchAll(/(\d+)([dhm])/g)) seconds += Number(n) * units[unit];
  return seconds;
}

function leftText(seconds) {
  const s = Math.max(0, Math.round(seconds));
  if (s < 3600) return `${Math.floor(s / 60)}m`;
  if (s < 86400) return `${Math.floor(s / 3600)}h${Math.floor((s % 3600) / 60)}m`;
  return `${Math.floor(s / 86400)}d${Math.floor((s % 86400) / 3600)}h`;
}

// A limit as the agent reported it at `time` (seconds), seen at `now`
// (seconds): how much is used, when the window starts again, and where the
// use lands at the reset at this pace, in percent (as the Claude Code
// status line shows it). None once the window has started again.
export function limitNow(limit, time, now) {
  const window = WINDOW[limit.name];
  if (!window) return null;
  const resetsAt = time + parseLeft(limit.left);
  if (resetsAt <= now) return null;
  const elapsed = Math.min(Math.max(now - (resetsAt - window), 1), window);
  const pace = Math.min(999, Math.round((limit.used * 100 * window) / elapsed));
  const level = pace >= 150 || limit.used >= 0.9 ? "high" : pace > 100 ? "warn" : "";
  return {
    name: LIMIT_NAME[limit.name],
    long: LIMIT_LONG[limit.name],
    used: Math.round(limit.used * 100),
    pace,
    left: leftText(resetsAt - now),
    level,
  };
}

// One limit next to its bar, short: "14→105%", the use now and where it
// lands at the reset at this pace. The tooltip says it in words.
export function limitText(limit) {
  return `${limit.used}→${limit.pace}%`;
}

export function limitTitle(limit) {
  return `Claude, okno ${limit.long}: zużyte ${limit.used}%, w tym tempie ${limit.pace}% przy resecie za ${limit.left}.`;
}

// A compaction in the conversation: "Kontekst skompaktowany: 88,6k → 3,7k".
export function compactText(entry) {
  return `Kontekst skompaktowany: ${tokens(entry.before)} → ${tokens(entry.after)}`;
}

// How full the conversation's context is, from the work of the latest
// answer: "22%", with the tokens in the tooltip. Amber from 70%, when the
// engine may soon compact it, red from 90%.
export function contextNow(work) {
  if (!work?.context || !work?.window) return null;
  const used = Math.min(100, Math.round((work.context / work.window) * 100));
  return {
    used,
    text: `${used}%`,
    title: `Kontekst rozmowy: ${tokens(work.context)} z ${tokens(work.window)} tokenów.`,
    level: used >= 90 ? "high" : used >= 70 ? "warn" : "",
  };
}
