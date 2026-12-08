const invoke = window.__TAURI__.core.invoke;
const $ = (id) => document.getElementById(id);
let entries = [];
let selected = null; // entry index in the save
let blueprint = null;
let slot = null; // path of the chosen save slot

const FAVORITE_LIMIT = 8;

function el(tag, props = {}, ...children) {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

// "SpObj_WindGenerator_A_01" -> "WindGenerator", "Enemy_Ganondorf_Miasma" -> "Ganondorf Miasma"
function label(name) {
  if (name.startsWith("Unreadable")) return name;
  const words = name.split("_").filter((w) => !/^(\d+|[A-Z]{1,2})$/.test(w));
  return (words.length > 1 ? words.slice(1) : words).join(" ");
}

function partList(parts) {
  if (!parts.length) return el("p", { textContent: "Empty" });
  return el("ul", {}, ...parts.map((p) => el("li", { textContent: `${p.count} × ${label(p.name)}`, title: p.name })));
}

function say(text, isError = false) {
  $("status").textContent = text;
  $("status").className = isError ? "error" : "";
}

const historyNumber = (entry) => entries.indexOf(entry) + 1;

function card(entry, caption) {
  const picture = el("div", { className: "picture" });
  if (entry.picture) picture.append(el("img", { src: entry.picture, alt: entry.parts.map((p) => `${p.count} ${label(p.name)}`).join(", ") }));
  else picture.append(partList(entry.parts));
  if (entry.favorite) picture.append(el("span", { className: "star", textContent: "★", title: "Favorite" }));
  const button = el("button", { type: "button", className: "card" }, picture, el("span", { className: "caption", textContent: caption }));
  button.setAttribute("aria-pressed", String(entry.index === selected));
  button.dataset.index = entry.index;
  button.addEventListener("click", () => select(entry.index));
  return el("li", {}, button);
}

function render() {
  const favorites = entries.filter((e) => e.favorite);
  $("empty").hidden = entries.length > 0;
  $("favorites-section").hidden = $("history-section").hidden = !entries.length;
  $("favorite-count").textContent = `${favorites.length} / ${FAVORITE_LIMIT}`;
  $("favorites").replaceChildren(...favorites.map((e, i) => card(e, `Favorite ${i + 1}`)));
  $("history").replaceChildren(...entries.map((e) => card(e, `History: ${historyNumber(e)}`)));
  showTarget();
}

function showTarget() {
  const entry = entries.find((e) => e.index === selected);
  if (!entry) {
    $("target").replaceChildren("Select an entry on the left.");
  } else {
    const preview = entry.picture ? [el("img", { src: entry.picture, alt: "" })] : [];
    $("target").replaceChildren(el("strong", { textContent: `History: ${historyNumber(entry)}` }), ...preview, partList(entry.parts));
  }
  $("replace").disabled = !entry || !blueprint;
  $("export").hidden = !entry?.parts.length || entry.parts[0].name.startsWith("Unreadable");
}

function select(index) {
  selected = index;
  for (const button of document.querySelectorAll("#lists .card")) {
    button.setAttribute("aria-pressed", String(Number(button.dataset.index) === index));
  }
  $("favorite").checked = entries.find((e) => e.index === index).favorite;
  showTarget();
}

// Reading and searching run in the background, so a reply for a slot or folder since left behind is dropped.
async function loadSlot() {
  const wanted = slot;
  entries = [];
  $("favorites").replaceChildren();
  $("history").replaceChildren();
  showTarget();
  let list = [];
  try {
    list = await invoke("load_slot", { slot: wanted });
  } catch (error) {
    if (wanted === slot) say(String(error), true);
  }
  if (wanted !== slot) return;
  entries = list;
  render();
}

function slotCard(s, isNewest) {
  const saved = new Date(s.modified).toLocaleString([], { dateStyle: "short", timeStyle: "short" });
  const picture = el("div", { className: "picture" });
  picture.append(s.picture ? el("img", { src: s.picture, alt: "Where you were" }) : el("span", { textContent: "No picture" }));
  const button = el("button", { type: "button", className: "card" }, picture,
    el("span", { className: "caption" }, el("strong", { textContent: `${s.name}${isNewest ? " · newest" : ""}` }), el("br"), saved));
  button.setAttribute("aria-pressed", String(s.path === slot));
  button.addEventListener("click", () => {
    if (s.path === slot) return;
    for (const other of $("slots").querySelectorAll(".card")) other.setAttribute("aria-pressed", String(other === button));
    slot = s.path;
    selected = null;
    say("");
    loadSlot();
  });
  return el("li", {}, button);
}

let folder = null;
let slots = []; // every slot found in the chosen folder
let search = 0; // number of the latest folder search

const newestOf = (list) => list.reduce((a, b) => (b.modified > a.modified ? b : a));

// The slot strip shows one save folder at a time, the one that holds the chosen `slot`.
function showSlots() {
  const { group } = slots.find((s) => s.path === slot);
  const shown = slots.filter((s) => s.group === group);
  const newest = newestOf(shown);
  $("group").value = group;
  $("slots").replaceChildren(...shown.map((s) => slotCard(s, s === newest)));
}

// Reads the slot list again too, so a save made since shows its new picture; `keep` is the slot to stay on.
async function openFolder(path, keep) {
  say("Searching for saves…");
  const mine = ++search;
  let found;
  try {
    found = await invoke("scan", { folder: path });
  } catch (error) {
    if (mine === search) throw error;
    return;
  }
  if (mine !== search) return;
  slots = found.slots;
  folder = path;
  slot = slots.some((s) => s.path === keep) ? keep : newestOf(slots).path;
  const groups = [...new Set(slots.map((s) => s.group))];
  $("group").replaceChildren(...groups.map((g) => {
    const count = slots.filter((s) => s.group === g).length;
    return el("option", { value: g, textContent: `${g} (${count})` });
  }));
  $("group").hidden = groups.length < 2;
  showSlots();
  $("reload").disabled = false;
  $("path").textContent = path;
  try { localStorage.setItem("folder", path); } catch {}
  if (slot !== keep) selected = null;
  say(found.partial ? "This folder is very large, so some saves may be missing. Choose a folder closer to them." : "");
  await loadSlot();
}

$("group").addEventListener("change", () => {
  slot = newestOf(slots.filter((s) => s.group === $("group").value)).path;
  selected = null;
  say("");
  showSlots();
  loadSlot();
});

$("folder").addEventListener("click", async () => {
  const chosen = await invoke("pick_folder");
  if (chosen) openFolder(chosen).catch((error) => say(String(error), true));
});
$("reload").addEventListener("click", () => openFolder(folder, slot).catch((error) => say(String(error), true)));

function choose(chosen) {
  blueprint = chosen;
  if (chosen) {
    const note = chosen.note ? [el("p", { textContent: chosen.note })] : [];
    $("blueprint").replaceChildren(el("strong", { textContent: chosen.name }), ...note, partList(chosen.parts));
  } else {
    $("blueprint").replaceChildren("No blueprint chosen.");
  }
  say("");
  showTarget();
  $("blueprint").scrollIntoView({ block: "nearest" });
}

let builtins = [];
invoke("builtin_blueprints").then((list) => {
  builtins = list;
  $("builtin").append(...list.map((b) => el("option", { value: b.source, textContent: b.name })));
}).catch((error) => say(String(error), true));

$("builtin").addEventListener("change", () => choose(builtins.find((b) => b.source === $("builtin").value) ?? null));

// `load` gives a blueprint, or null when the user cancels.
async function useFile(load) {
  try {
    const chosen = await load();
    if (!chosen) return;
    $("builtin").value = "";
    choose(chosen);
  } catch (error) {
    $("builtin").value = "";
    choose(null);
    say(String(error), true);
  }
}

$("pick").addEventListener("click", () => useFile(() => invoke("pick_blueprint")));

window.__TAURI__.event.listen("tauri://drag-drop", ({ payload }) => {
  const path = payload.paths.find((p) => /\.(cai|txt)$/i.test(p)) ?? payload.paths[0];
  // not while the confirmation names the blueprint it is about to write
  if (path && !$("confirm").open) useFile(() => invoke("open_blueprint", { path }));
});

$("export").addEventListener("click", async () => {
  const entry = entries.find((e) => e.index === selected);
  // the file is suggested by its parts: "Wheel Stick.cai"
  const name = [...new Set(entry.parts.map((p) => label(p.name)))].slice(0, 3).join(" ").replace(/[^\p{L}\p{N} -]+/gu, " ").trim();
  say("");
  try {
    const file = await invoke("export_entry", { slot, index: entry.index, name: `${name || "Autobuild"}.cai` });
    if (file) say(`Saved: ${file}`);
  } catch (error) {
    say(String(error), true);
  }
});

$("replace").addEventListener("click", () => {
  const entry = entries.find((e) => e.index === selected);
  $("confirm-text").textContent = `Replace History: ${historyNumber(entry)} with ${blueprint.name}?`;
  $("confirm").returnValue = "";
  $("confirm").showModal();
});

$("confirm").addEventListener("close", async () => {
  if ($("confirm").returnValue !== "ok") return;
  $("replace").disabled = true;
  try {
    const backup = await invoke("replace_entry", {
      slot, index: selected, blueprint: blueprint.source, favorite: $("favorite").checked,
    });
    await loadSlot();
    say(`Done. Backup: ${backup}`);
  } catch (error) {
    showTarget();
    say(String(error), true);
  }
});

let remembered = null;
try { remembered = localStorage.getItem("folder"); } catch {}
if (remembered) openFolder(remembered).catch((error) => say(String(error), true));

invoke("check_update").then((version) => {
  if (!version) return;
  $("update").textContent = `Update to ${version} and restart`;
  $("update").hidden = false;
}).catch(() => {}); // offline: the app works without it

$("update").addEventListener("click", async () => {
  $("update").disabled = true;
  say("Downloading the update…");
  try {
    await invoke("install_update");
  } catch (error) {
    $("update").disabled = false;
    say(`The update failed: ${error}`, true);
  }
});
