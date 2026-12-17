// The board: the Rust side watches the open file and sends its text on each
// change; this script draws it with marked and KaTeX.

import { drawBoard } from "./math.js";
import { boardLabel, boardName } from "./words.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const pane = document.getElementById("board-pane");
const board = document.getElementById("board");
const note = document.getElementById("note");
const head = document.getElementById("board-head");

let shownPath = null;
let shownReady = false;
let shownConversation = null;
let shownVersion = -1;

// The boards of the open conversation, as tabs above the board, and the
// board and conversation they were read for. One board needs no tabs: the
// line then names its file.
let tabs = [];
let tabsFor = null;
let lastSnapshot = null;

function drawHead(snapshot) {
  lastSnapshot = snapshot;
  head.title = snapshot.path ?? "";
  head.hidden = !snapshot.path || !snapshot.ready;
  if (tabs.length < 2) {
    head.textContent = boardLabel(snapshot.path, snapshot.missing);
    return;
  }
  head.replaceChildren(
    ...tabs.map((tab) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = tab.open ? "tab open" : "tab";
      button.textContent = boardName(tab.path);
      button.title = tab.path;
      button.addEventListener("click", () => invoke("board_show", { path: tab.path }));
      return button;
    }),
  );
}

async function loadTabs(snapshot) {
  const key = `${snapshot.conversation} ${snapshot.path}`;
  tabsFor = key;
  let list = [];
  try {
    list = await invoke("board_list");
  } catch {}
  if (tabsFor !== key) return;
  tabs = list;
  drawHead(lastSnapshot);
}

function atBottom() {
  return pane.scrollTop > 0 && pane.scrollTop + pane.clientHeight >= pane.scrollHeight - 4;
}

function show(snapshot) {
  if (snapshot.version <= shownVersion) return;
  shownVersion = snapshot.version;
  const samePath = snapshot.path === shownPath;
  const becameReady = snapshot.ready !== shownReady;
  const otherConversation = snapshot.conversation !== shownConversation;
  shownPath = snapshot.path;
  shownReady = snapshot.ready;
  shownConversation = snapshot.conversation;
  // Load the conversation again for a new board or a new conversation, and
  // once a project on another host has connected.
  if (!samePath || becameReady || otherConversation) {
    window.dispatchEvent(new CustomEvent("board-path"));
  }

  drawHead(snapshot);
  if (snapshot.ready && (!samePath || becameReady || otherConversation)) loadTabs(snapshot);

  if (!snapshot.path) {
    note.textContent = "Otwórz plik Markdown: Plik → Otwórz (⌘O).";
    note.hidden = false;
    return;
  }

  note.textContent = snapshot.error ? `${snapshot.error} ${snapshot.path}` : "";
  note.hidden = !snapshot.error;

  if (snapshot.missing) {
    board.replaceChildren(
      Object.assign(document.createElement("p"), {
        className: "empty",
        textContent:
          "Ta rozmowa nie ma jeszcze tablicy. Agent założy ją przy pierwszym kroku albo nowym zadaniu.",
      }),
    );
    return;
  }

  if (snapshot.text == null) {
    if (!samePath) board.innerHTML = "";
    return;
  }

  // A board shown for the first time goes where the reader left it, or to
  // the bottom, to the latest steps. Then the agent adds steps at the end:
  // a reader at the bottom follows them, and anyone else keeps their place.
  const first = snapshot.path !== drawnPath;
  const followEnd = !first && atBottom();
  const y = pane.scrollTop;
  drawBoard(board, snapshot.text);
  drawnPath = snapshot.path;
  if (first) {
    const saved = places()[snapshot.path];
    pane.scrollTop = typeof saved === "number" ? saved : pane.scrollHeight;
  } else {
    pane.scrollTop = followEnd ? pane.scrollHeight : y;
  }
}

// Where the reader left each board: a scroll position, or "end" for the
// bottom. localStorage keeps the latest boards for the next start. Without
// it, a board opens at the bottom.
const PLACES = "lemat.board-places";
const KEPT = 100;
let drawnPath = null;
let saveLater = null;

function places() {
  try {
    return JSON.parse(localStorage.getItem(PLACES) ?? "{}") ?? {};
  } catch {
    return {};
  }
}

function savePlace() {
  if (!drawnPath) return;
  const all = places();
  const end = pane.scrollTop + pane.clientHeight >= pane.scrollHeight - 4;
  // The newest board goes last, so that the oldest ones drop out first.
  delete all[drawnPath];
  all[drawnPath] = end ? "end" : Math.round(pane.scrollTop);
  const paths = Object.keys(all);
  for (const old of paths.slice(0, Math.max(0, paths.length - KEPT))) delete all[old];
  try {
    localStorage.setItem(PLACES, JSON.stringify(all));
  } catch {}
}

pane.addEventListener("scroll", () => {
  clearTimeout(saveLater);
  saveLater = setTimeout(savePlace, 300);
});

await listen("board", (event) => show(event.payload));
show(await invoke("board_current"));
