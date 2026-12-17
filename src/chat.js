// The conversation panel: the messages, the agent's work folded above each
// answer, and the text field. The Rust side runs the agent and sends each
// new history entry as an event.

import { drawMarkdown } from "./math.js";
import { compactText, contextNow, limitNow, limitText, limitTitle, metaLine, workSummary } from "./words.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const messages = document.getElementById("messages");
const input = document.getElementById("input");
const send = document.getElementById("send");
const stop = document.getElementById("stop");
const engine = document.getElementById("engine");
const model = document.getElementById("model");
const modelOther = document.getElementById("model-other");
const permissions = document.getElementById("permissions");
const ownMcp = document.getElementById("own-mcp");

let live = null;
// The open conversation. Events of another one (the agent may still work
// in the one the user left) do not belong in this view.
let shown = null;

// Claude's plan limits as it last reported them, with the time (seconds),
// in any conversation. They belong to the account, so the latest report
// counts, and localStorage keeps it for the next start.
const usage = document.getElementById("usage");
let limits = null;
try {
  limits = JSON.parse(localStorage.getItem("lemat.limits") ?? "null");
} catch {}

function noteLimits(list, time) {
  if (!list?.length || time == null) return;
  if (limits && limits.time > time) return;
  limits = { list, time };
  try {
    localStorage.setItem("lemat.limits", JSON.stringify(limits));
  } catch {}
  showLimits();
}

// The use of Claude's plan (five hours, seven days) and the context of
// the open conversation, as three thin bars in one line. Each bar: its
// short name, the bar, a short number; the tooltip says it in words.
function showLimits() {
  const now = Date.now() / 1000;
  const parts = (limits?.list ?? []).map((l) => limitNow(l, limits.time, now)).filter(Boolean);
  const meters = parts.map((l) =>
    meter(l.name, l.used, l.pace, limitText(l), l.level, `${limitTitle(l)} ${PACE}`),
  );
  if (context) meters.push(contextMeter());
  usage.hidden = !meters.length;
  usage.replaceChildren(...meters);
}

const PACE =
  "Pełny pasek: zużyte teraz. Jasna część: dokąd dojdziesz do resetu w tym tempie. Czerwony znacznik: przekroczysz limit.";

// One bar. The solid part is `used` (percent). The pale part runs to
// `pace`, where the use lands at the reset, and a mark at the end says it
// goes past the limit.
function meter(name, used, pace, text, level, title) {
  // One box: the bar fills its background, and the words sit on top, as
  // in an old progress bar. A separate text next to a thin bar left the
  // bar too short in a narrow panel.
  const node = element("div", `meter ${level}`);
  node.title = title;
  const now = element("div", "used");
  now.style.width = `${Math.min(used, 100)}%`;
  if (pace != null) {
    const ahead = element("div", "pace");
    ahead.style.left = `${Math.min(used, 100)}%`;
    ahead.style.width = `${Math.max(Math.min(pace, 100) - used, 0)}%`;
    node.append(ahead);
  }
  node.append(now);
  if (pace > 100) node.append(element("div", "over"));
  const label = element("span", "label");
  label.append(element("b", null, name), ` ${text}`);
  node.append(label);
  return node;
}

// The context meter compacts the context, but only on a second click:
// the first one turns it into a button that asks. It goes back after a
// few seconds, or on Escape.
let compactAsked = null;

function contextMeter() {
  const title = `${context.title} Kliknij, aby skompaktować (⇧⌘K).`;
  const node = meter("ctx", context.used, null, context.text, context.level, title);
  node.classList.add("compact-here");
  if (compactAsked) {
    node.classList.add("asking");
    node.title = "Kliknij jeszcze raz, aby skompaktować kontekst. Esc albo 5 sekund: nie.";
    node.querySelector(".label").textContent = "Kompaktować?";
  }
  node.addEventListener("click", () => {
    if (compactAsked) {
      stopAsking();
      invoke("chat_compact");
    } else {
      compactAsked = setTimeout(stopAsking, 5000);
      showLimits();
    }
  });
  return node;
}

function stopAsking() {
  clearTimeout(compactAsked);
  compactAsked = null;
  showLimits();
}

window.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && compactAsked) {
    event.stopImmediatePropagation();
    stopAsking();
  }
}, { capture: true });

// The context of the open conversation, from its latest answer or from
// the agent's work while it runs.
let context = null;

function noteContext(work) {
  const now = contextNow(work);
  if (!now) return;
  context = now;
  showLimits();
}
setInterval(showLimits, 60_000);

// The agent's question that waits for an answer, with the option the
// arrows point at and the options ticked so far.
const dialog = document.getElementById("question");
let asked = null;

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
}

function nearEnd() {
  return messages.scrollTop + messages.clientHeight >= messages.scrollHeight - 40;
}

function toEnd() {
  messages.scrollTop = messages.scrollHeight;
}

// The work stays folded: the answer matters, the work explains it on click.
function workView(work, running, by) {
  const details = element("details", "work");
  details.append(element("summary", null, running ? workSummary(work, true) : metaLine(by, work)));
  if (work.thinking) details.append(element("p", "thinking", work.thinking));
  if (work.steps?.length) details.append(stepList(work.steps));
  return details;
}

// The tool calls. A step that started a subagent holds the subagent's own
// calls, indented under it.
function stepList(steps) {
  const list = element("ol", "steps");
  for (const step of steps) {
    const item = element("li", `step ${step.state}`);
    item.append(element("span", "name", step.name));
    if (step.detail) item.append(element("span", "detail", ` ${step.detail}`));
    if (step.result) item.append(element("div", "result", step.result));
    if (step.steps?.length) item.append(stepList(step.steps));
    list.append(item);
  }
  return list;
}

function hasWork(work) {
  return work && (work.thinking || work.steps?.length);
}

function entryView(entry) {
  switch (entry.kind) {
    case "user":
      return element("div", "message user", entry.text);
    case "agent": {
      const node = element("div", "message agent");
      if (hasWork(entry.work)) node.append(workView(entry.work, false, entry.by));
      else if (entry.by) node.append(element("div", "work", entry.by));
      const answer = element("div", "answer");
      drawMarkdown(answer, entry.text);
      node.append(answer);
      return node;
    }
    case "question": {
      const node = element("div", "message asked");
      node.append(element("div", "work", `Pytanie: ${entry.text}`));
      if (entry.detail) node.append(element("code", "detail", entry.detail));
      node.append(element("div", "said", `Odpowiedź: ${entry.answer}`));
      return node;
    }
    case "error": {
      const node = element("div", "message agent");
      if (hasWork(entry.work)) node.append(workView(entry.work, false));
      node.append(element("div", "error", entry.text));
      // A message that never reached the agent can go again now.
      if (entry.undelivered) {
        const again = element("button", "again", "Wyślij ponownie");
        again.type = "button";
        again.addEventListener("click", () => {
          again.disabled = true;
          invoke("chat_send", { text: entry.undelivered }).catch((error) =>
            add({ kind: "error", text: String(error), work: {} }),
          );
        });
        node.append(again);
      }
      return node;
    }
    case "compact":
      return element("div", "message compact", compactText(entry));
    default:
      return null;
  }
}

function add(entry) {
  const follow = nearEnd();
  const view = entryView(entry);
  if (!view) return;
  if (entry.kind !== "user") clearLive();
  messages.insertBefore(view, live);
  if (follow || entry.kind === "user") toEnd();
}

function clearLive() {
  live?.remove();
  live = null;
}

function showProgress(work) {
  const follow = nearEnd();
  const open = live?.querySelector("details")?.open ?? false;
  const view = element("div", "message agent live");
  const details = workView(work, true);
  details.open = open;
  view.append(details);
  if (live) live.replaceWith(view);
  else messages.append(view);
  live = view;
  if (follow) toEnd();
}

function setRunning(running) {
  stop.hidden = !running;
  send.hidden = running;
  if (running && !live) showProgress({});
  if (!running) clearLive();
}

function drawQuestion() {
  const q = asked.question;
  dialog.querySelector(".title").textContent = q.tool
    ? `Agent chce użyć narzędzia ${q.tool}`
    : "Agent pyta";
  dialog.querySelector(".text").textContent = q.text;
  const detail = dialog.querySelector(".detail");
  detail.textContent = q.detail;
  detail.hidden = !q.detail;
  const list = dialog.querySelector(".options");
  list.replaceChildren(
    ...q.options.map((option, i) => {
      const item = element("li", null, option);
      item.classList.toggle("current", i === asked.current);
      item.classList.toggle("ticked", asked.ticked.has(i));
      item.addEventListener("click", () => {
        asked.current = i;
        if (q.multiple) tick();
        else answer("chose");
      });
      return item;
    }),
  );
  list.hidden = q.options.length === 0;
  const choosing = q.options.length > 0;
  dialog.querySelector(".yes").textContent = choosing ? "Wybierz (Enter)" : "Tak (Enter)";
  dialog.querySelector(".no").textContent = choosing ? "Anuluj (Esc)" : "Nie (Esc)";
  dialog.querySelector(".hint").textContent = !choosing
    ? ""
    : q.multiple
      ? "↑↓ wybór · Spacja zaznacza"
      : "↑↓ wybór";
}

function showQuestion(question) {
  asked = question ? { question, current: 0, ticked: new Set() } : null;
  dialog.hidden = !asked;
  if (asked) {
    drawQuestion();
    dialog.scrollIntoView({ block: "nearest" });
  }
}

function tick() {
  if (asked.ticked.has(asked.current)) asked.ticked.delete(asked.current);
  else asked.ticked.add(asked.current);
  drawQuestion();
}

function answer(kind) {
  if (!asked) return;
  const q = asked.question;
  let chosen = [];
  if (kind === "yes" && q.options.length > 0) {
    kind = "chose";
  }
  if (kind === "chose") {
    chosen = q.multiple && asked.ticked.size > 0 ? [...asked.ticked].sort((a, b) => a - b) : [asked.current];
  }
  showQuestion(null);
  invoke("chat_answer", { kind, chosen });
  input.focus();
}

dialog.querySelector(".yes").addEventListener("click", () => answer("yes"));
dialog.querySelector(".no").addEventListener("click", () => answer("no"));

// While a question waits, its keys come first: a game pad sends A as
// Return and B as Escape, so these must answer the dialog, not send a
// message or stop the agent.
window.addEventListener(
  "keydown",
  (event) => {
    if (!asked || event.isComposing) return;
    const count = asked.question.options.length;
    const keys = {
      Enter: () => answer("yes"),
      Escape: () => answer("no"),
      ArrowDown: () => count && ((asked.current = (asked.current + 1) % count), drawQuestion()),
      ArrowUp: () => count && ((asked.current = (asked.current + count - 1) % count), drawQuestion()),
      " ": () => asked.question.multiple && tick(),
    };
    keys.ArrowRight = keys.ArrowDown;
    keys.ArrowLeft = keys.ArrowUp;
    const act = keys[event.key];
    if (!act) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    act();
  },
  { capture: true },
);

async function load() {
  const state = await invoke("chat_state");
  messages.replaceChildren();
  live = null;
  shown = state?.conversation ?? null;
  input.disabled = !state;
  input.placeholder = state
    ? "Powiedz, co dalej… (Enter wysyła, Esc zatrzymuje)"
    : "Rozmowa zacznie się, gdy tablica się otworzy.";
  context = null;
  for (const entry of state?.entries ?? []) {
    add(entry);
    noteLimits(entry.work?.limits, entry.time);
    noteContext(entry.work);
  }
  showLimits();
  setRunning(state?.running ?? false);
  for (const control of [engine, model, permissions, ownMcp]) control.disabled = !state;
  if (state) {
    engine.value = state.engine;
    permissions.value = state.permissions;
    ownMcp.checked = state.own_mcp;
    savedModel = state.model;
    offerModels(state.engine, state.model);
    // A remote project enables the field only after it connects, so the
    // focus from the start did not take. Dictation needs it there.
    if (document.activeElement === document.body) input.focus();
  }
  toEnd();
}

// The value of the list's last row, which shows the field for a model name
// that is not on the list.
const OTHER = "\u0000other";

// The model the conversation has now, to go back to when the user gives up
// typing another one.
let savedModel = null;

function option(value, label) {
  return Object.assign(document.createElement("option"), { value, textContent: label ?? value });
}

// Own MCP servers are Claude Code's setting: pi and Codex always load
// theirs.
function showOwnMcp() {
  ownMcp.closest("label").hidden = engine.value !== "claude";
}

// The models to choose from. For pi they come from pi itself, on the
// machine where it runs. `current` stays on the list even if the engine
// does not name it. Returns the engine's own list.
async function offerModels(name, current) {
  let list = [];
  try {
    list = await invoke("chat_models", { engine: name });
  } catch {}
  const rows = [...list];
  if (name === "codex" && !rows.includes("")) rows.unshift("");
  if (current != null && !rows.includes(current)) rows.unshift(current);
  model.replaceChildren(
    ...rows.map((m) => option(m, m === "" ? "(domyślny)" : m)),
    option(OTHER, "Inny…"),
  );
  if (current != null) model.value = current;
  modelOther.hidden = true;
  showOwnMcp();
  return list;
}

// A change applies to the next message. Lemat saves it in the
// conversation; a new engine gets the history in a new session.
async function saveOptions() {
  try {
    await invoke("chat_set_options", {
      options: {
        engine: engine.value,
        model: model.value === OTHER ? "" : model.value,
        permissions: permissions.value,
        ownMcp: ownMcp.checked,
      },
    });
    if (model.value !== OTHER) savedModel = model.value;
  } catch (error) {
    add({ kind: "error", text: String(error), work: {} });
  }
  input.focus();
}

engine.addEventListener("change", async () => {
  const list = await offerModels(engine.value, null);
  // A Claude alias means nothing to pi, and the other way round.
  model.value = list[0] ?? (engine.value === "codex" ? "" : OTHER);
  if (model.value === OTHER) {
    modelOther.hidden = false;
    modelOther.focus();
  } else {
    await saveOptions();
  }
});
model.addEventListener("change", () => {
  if (model.value !== OTHER) return saveOptions();
  modelOther.hidden = false;
  modelOther.value = "";
  modelOther.focus();
});
// A typed model name joins the list and becomes the choice.
function takeOtherModel() {
  const name = modelOther.value.trim();
  modelOther.hidden = true;
  if (!name) return offerModels(engine.value, savedModel).then(() => input.focus());
  model.insertBefore(option(name), model.lastElementChild);
  model.value = name;
  saveOptions();
}
modelOther.addEventListener("keydown", (event) => {
  if (event.key === "Enter") {
    event.preventDefault();
    takeOtherModel();
  } else if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    modelOther.value = "";
    takeOtherModel();
  }
});
permissions.addEventListener("change", saveOptions);
ownMcp.addEventListener("change", saveOptions);

async function submit() {
  const text = input.value.trim();
  if (!text) return;
  input.value = "";
  try {
    await invoke("chat_send", { text });
  } catch (error) {
    add({ kind: "error", text: String(error), work: {} });
  }
}

input.addEventListener("keydown", (event) => {
  // Enter sends; Shift+Enter starts a new line. An input method that is
  // still composing a word keeps its Enter.
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    submit();
  }
});
send.addEventListener("click", submit);
stop.addEventListener("click", () => invoke("chat_stop"));
window.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !stop.hidden) invoke("chat_stop");
});

// Dictation types into the focused field, so the field keeps the focus.
window.addEventListener("focus", () => {
  if (!input.disabled) input.focus();
});

// The limits belong to the account, so any conversation updates them.
await listen("chat", ({ payload }) => {
  noteLimits(payload.entry.work?.limits, payload.entry.time);
  if (payload.conversation !== shown) return;
  add(payload.entry);
  noteContext(payload.entry.work);
});
await listen("chat-progress", ({ payload }) => {
  noteLimits(payload.work?.limits, Date.now() / 1000);
  if (payload.conversation !== shown) return;
  showProgress(payload.work);
  noteContext(payload.work);
});
await listen("chat-running", (event) => setRunning(event.payload));
await listen("chat-question", (event) => showQuestion(event.payload));
window.addEventListener("board-path", load);
await load();
showLimits();
input.focus();
