// The widths of the conversation panel and the side panel: drag the edge
// of a panel, and double-click it to go back to the normal width. The
// widths stay in localStorage, a convenience of this machine: without it
// the panels keep their normal widths.

const root = document.documentElement;

function remembered(name) {
  try {
    return localStorage.getItem(`lemat.${name}`);
  } catch {
    return null;
  }
}

function remember(name, value) {
  try {
    if (value) localStorage.setItem(`lemat.${name}`, value);
    else localStorage.removeItem(`lemat.${name}`);
  } catch {}
}

// `widthAt` turns the pointer's x into the panel's width.
function resizable(handle, name, widthAt) {
  const saved = remembered(name);
  if (saved) root.style.setProperty(`--${name}`, saved);

  handle.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    event.preventDefault();
    handle.setPointerCapture(event.pointerId);
    document.body.classList.add("resizing");
    const move = (e) => {
      const width = Math.min(Math.max(widthAt(e.clientX), 220), window.innerWidth * 0.7);
      root.style.setProperty(`--${name}`, `${Math.round(width)}px`);
    };
    const up = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
      document.body.classList.remove("resizing");
      remember(name, root.style.getPropertyValue(`--${name}`));
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
  });

  handle.addEventListener("dblclick", () => {
    root.style.removeProperty(`--${name}`);
    remember(name, null);
  });
}

resizable(document.getElementById("chat-resizer"), "chat-width", (x) => window.innerWidth - x);
resizable(document.getElementById("side-resizer"), "side-width", (x) => x);
