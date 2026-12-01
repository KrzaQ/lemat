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

export function tokens(n) {
  return n >= 1000 ? `${(n / 1000).toFixed(1).replace(".0", "")}k` : `${n}`;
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

// The line above an answer: who answered, then the work.
export function metaLine(by, work) {
  return [by, work ? workSummary(work) : ""].filter(Boolean).join(" · ");
}

// One line about the agent's work: "3 narzędzia · 12 s · 41k → 1.2k".
export function workSummary(work, running = false) {
  const parts = [];
  const steps = work.steps?.length ?? 0;
  if (steps) parts.push(`${steps} ${plural(steps, "narzędzie", "narzędzia", "narzędzi")}`);
  else if (work.thinking) parts.push("myślenie");
  if (work.seconds != null) parts.push(seconds(work.seconds));
  if (work.input) parts.push(`${tokens(work.input)} → ${tokens(work.output ?? 0)}`);
  const text = parts.join(" · ");
  return running ? `Pracuje… ${text}`.trim() : text;
}
