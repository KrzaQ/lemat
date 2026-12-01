// The recent conversations: the start screen when nothing is open, the
// side panel on the left (☰), and the "New project" dialog. The list comes
// from Lemat's copy on this machine, so it shows without SSH.

import { when } from "./words.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const start = document.getElementById("start");
const startList = document.getElementById("start-list");
const side = document.getElementById("side");
const sideList = document.getElementById("side-list");
const toggle = document.getElementById("side-toggle");
const dialog = document.getElementById("new-project");
const title = dialog.querySelector(".title");
const filter = dialog.querySelector(".filter");
const problem = dialog.querySelector(".error");
const choices = dialog.querySelector(".choices");

let recent = { projects: [], open: null };

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
}

function button(className, onClick) {
  const node = element("button", className);
  node.type = "button";
  node.addEventListener("click", onClick);
  return node;
}

const nameOf = (conversation) => conversation.name || "Nowa rozmowa";
// Where a project lives, as "server: ~/notes" or "ten Mac: ~/notes".
const placeOf = (project) => `${project.host ?? "ten Mac"}: ${project.folder ?? "?"}`;

// A project's name, with its host and folder under it.
function projectHead(project) {
  const head = element("div", "project-head");
  const words = element("div", "words");
  words.append(element("span", "project-name", project.name));
  words.append(element("span", "place", placeOf(project)));
  head.append(words);
  return head;
}
const isOpen = (project, conversation) =>
  recent.open?.target === project.target && recent.open?.conversation === conversation.id;

function openConversation(project, conversation) {
  invoke("conversation_open", { target: project.target, id: conversation?.id ?? null });
  setSide(false);
}

function newConversation(project) {
  invoke("conversation_new", { target: project?.target ?? null });
  setSide(false);
}

// One row: the conversation's name, when, and what the agent said last.
function row(project, conversation) {
  const node = button("conversation", () => openConversation(project, conversation));
  if (isOpen(project, conversation)) node.classList.add("open");
  node.append(element("span", "name", nameOf(conversation)));
  node.append(element("span", "meta", when(conversation.updated)));
  if (conversation.summary) node.append(element("span", "summary", conversation.summary));
  return node;
}

// A project that Lemat knows, but whose list it has not read yet.
function unread(project) {
  const node = button("conversation", () => openConversation(project, null));
  node.append(element("span", "name", "Otwórz projekt"));
  node.append(element("span", "meta", "Jego rozmowy pokażą się po otwarciu."));
  return node;
}

// The start screen: one card for each project, the newest first.
const SHOWN = 6;

function drawStart() {
  const cards = recent.projects.map((project) => {
    const card = element("li", "project");
    card.append(projectHead(project));
    const list = project.conversations.slice(0, SHOWN);
    for (const conversation of list) card.append(row(project, conversation));
    if (!list.length) card.append(unread(project));
    const more = project.conversations.length - list.length;
    if (more > 0) card.append(element("p", "hint", `I jeszcze ${more} w panelu ☰.`));
    const add = button("new", () => newConversation(project));
    add.textContent = "+ Nowa rozmowa w tym projekcie";
    card.append(add);
    return card;
  });
  if (!cards.length) {
    const li = element("li");
    li.append(element("p", "hint", "Nie ma jeszcze projektów. Zacznij od nowego projektu."));
    cards.push(li);
  }
  startList.replaceChildren(...cards);
}

function drawSide() {
  const groups = recent.projects.map((project) => {
    const group = element("section", "project");
    const head = projectHead(project);
    const add = button("add", () => newConversation(project));
    add.textContent = "+";
    add.title = "Nowa rozmowa w tym projekcie";
    head.append(add);
    group.append(head);
    if (!project.conversations.length) group.append(unread(project));
    for (const conversation of project.conversations) group.append(row(project, conversation));
    return group;
  });
  sideList.replaceChildren(...groups);
}

async function refresh() {
  try {
    recent = await invoke("recent_list");
  } catch {
    return;
  }
  drawStart();
  drawSide();
}

// The start screen covers the window while nothing is open.
function setStart(visible) {
  const was = !start.hidden;
  start.hidden = !visible;
  toggle.hidden = visible;
  if (visible) {
    setSide(false);
    if (!was) startList.querySelector("button")?.focus();
  }
}

function setSide(open) {
  document.body.classList.toggle("side-open", open);
  toggle.setAttribute("aria-expanded", String(open));
  if (open) {
    (sideList.querySelector(".open") ?? sideList.querySelector("button"))?.focus();
  } else if (side.contains(document.activeElement)) {
    document.getElementById("input").focus();
  }
}

toggle.addEventListener("click", () => setSide(!document.body.classList.contains("side-open")));
document.getElementById("side-new").addEventListener("click", () => newConversation(null));

// The arrows move between the rows of the list that has the focus.
function moveFocus(container, event) {
  const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
  if (!step) return false;
  const buttons = [...container.querySelectorAll("button")].filter((b) => b.offsetParent);
  const at = buttons.indexOf(document.activeElement);
  if (at < 0) return false;
  buttons[Math.min(Math.max(at + step, 0), buttons.length - 1)].focus();
  event.preventDefault();
  return true;
}

start.addEventListener("keydown", (event) => moveFocus(start, event));
side.addEventListener("keydown", (event) => {
  if (moveFocus(side, event)) return;
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    setSide(false);
  }
});

// "New project": first the host, then the folder on it.

let step = null;

function showChoices(items) {
  choices.replaceChildren(...items.map(([label, act, className]) => {
    const li = element("li");
    const node = button(className ?? "choice", act);
    node.textContent = label;
    li.append(node);
    return li;
  }));
}

function say(error) {
  problem.textContent = error ?? "";
  problem.hidden = !error;
}

async function chooseHost() {
  step = { kind: "host", hosts: await invoke("project_hosts") };
  title.textContent = "Nowy projekt: gdzie?";
  filter.hidden = false;
  filter.value = "";
  say(null);
  drawHosts();
  filter.focus();
}

function drawHosts() {
  const words = filter.value.trim().toLowerCase();
  const hosts = step.hosts.filter((h) => h.toLowerCase().includes(words));
  const items = [["Ten Mac", () => chooseFolder(null, "~")]];
  for (const host of hosts) items.push([host, () => chooseFolder(host, "~")]);
  showChoices(items);
}

async function chooseFolder(host, folder) {
  say(null);
  title.textContent = `${host ?? "Ten Mac"}: łączę…`;
  let view;
  try {
    view = await invoke("project_folders", { host, folder });
  } catch (error) {
    say(String(error));
    title.textContent = `${host ?? "Ten Mac"}: ${folder}`;
    return;
  }
  step = { kind: "folder", host, folder: view.folder };
  filter.hidden = true;
  title.textContent = `${host ?? "Ten Mac"}: ${view.folder}`;
  const join = (name) => `${view.folder.replace(/\/$/, "")}/${name}`;
  const items = [
    ["✓ Wybierz ten folder", () => create(host, view.folder), "pick"],
    ["↑ Wyżej", () => chooseFolder(host, `${view.folder}/..`)],
    ...view.folders.map((name) => [`${name}/`, () => chooseFolder(host, join(name))]),
  ];
  showChoices(items);
  choices.querySelector("button")?.focus();
}

async function create(host, folder) {
  try {
    await invoke("project_create", { host, folder });
    closeDialog();
  } catch (error) {
    say(String(error));
  }
}

function openDialog() {
  setSide(false);
  dialog.hidden = false;
  chooseHost();
}

function closeDialog() {
  dialog.hidden = true;
  step = null;
  (start.hidden ? document.getElementById("input") : startList.querySelector("button"))?.focus();
}

for (const node of document.querySelectorAll(".new-project")) node.addEventListener("click", openDialog);

filter.addEventListener("input", () => step?.kind === "host" && drawHosts());
filter.addEventListener("keydown", (event) => {
  // Enter in the filter takes the first host that matches, or this Mac
  // when the filter is empty.
  if (event.key === "Enter") {
    event.preventDefault();
    const rows = choices.querySelectorAll("button");
    (filter.value.trim() ? (rows[1] ?? rows[0]) : rows[0])?.click();
  } else if (event.key === "ArrowDown") {
    event.preventDefault();
    choices.querySelector("button")?.focus();
  }
});

dialog.addEventListener(
  "keydown",
  (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopImmediatePropagation();
      if (step?.kind === "folder") chooseHost();
      else closeDialog();
      return;
    }
    if (event.target !== filter && moveFocus(choices, event)) {
      event.stopImmediatePropagation();
    }
  },
  { capture: true },
);

await listen("recent", refresh);
await listen("side-panel", () => setSide(!document.body.classList.contains("side-open")));
await listen("board", (event) => setStart(!event.payload.path));
await refresh();
setStart(!(await invoke("board_current")).path);
