"use strict";

const $ = id => document.getElementById(id);
const all = selector => [...document.querySelectorAll(selector)];
const box = $("body");
const mac = /Mac|iPhone|iPad/.test(navigator.platform);
const keyName = text => mac ? text : text.replace(/⌘/g, "Ctrl+").replace(/⇧/g, "Shift+");
const paths = {
  star: "m12 2.3 3 6.1 6.8 1-4.9 4.8 1.1 6.7-6-3.2-6 3.2 1.1-6.7-4.9-4.8 6.8-1Z",
  refresh: "M20 4v6h-6M4 20v-6h6M4.4 9A8 8 0 0 1 19 7.7L20 10M4 14l1 2.3A8 8 0 0 0 19.6 15",
  history: "M3 4v6h6M4 9a9 9 0 1 1 0 7M12 7v5l4 2",
  folder: "M2 8V6a2 2 0 0 1 2-2h6l2 3h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2Zm0 2h20",
  right: "m9 6 6 6-6 6",
  down: "m6 9 6 6 6-6",
  write: "M12 4H5a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h13a2 2 0 0 0 2-2v-7M16 5l3 3M9 12l9-9a2.1 2.1 0 0 1 3 3l-9 9-4 1z",
  download: "M12 3v12m-5-5 5 5 5-5M3 15v4a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-4",
  search: "M17.5 10.5a7 7 0 1 1-14 0 7 7 0 0 1 14 0Zm-2 5 5 5",
  files: "M8 3h12v15H8zM4 7v14h12m-5-13h6m-6 4h4",
  draft: "M4 17 17.8 3.2a2.12 2.12 0 0 1 3 3L7 20l-4 1zm11-11 3 3M13 21h8",
  page: "M5 3h9l5 5v13H5zM14 3v6h5M9 13h6m-6 4h4",
  outline: "M4 5h16M4 12h4m4 0h8M4 19h4m4 0h8",
  filter: "M3 5h18l-7 8v5l-4 2v-7Z",
  sort: "M3 6h12M3 12h8M3 18h5M18 6v13m-3-3 3 3 3-3",
  plus: "M12 5v14M5 12h14",
  settings: "m10 2-.7 2.4-2.4 1.4-2.4-.6-2 3.6L4.2 11v2l-1.7 2.2 2 3.6 2.4-.6 2.4 1.4L10 22h4l.7-2.4 2.4-1.4 2.4.6 2-3.6-1.7-2.2v-2l1.7-2.2-2-3.6-2.4.6-2.4-1.4L14 2zm5.6 10a3.6 3.6 0 1 1-7.2 0 3.6 3.6 0 0 1 7.2 0Z",
  keyboard: "M2 5h20v14H2zM6 9h.1m3.9 0h.1m3.9 0h.1m3.9 0h.1M6 12h.1m3.9 0h.1m3.9 0h.1m3.9 0h.1M9 15h6",
  sidebar: "M3 4h18v16H3zM9 4v16",
  check: "m4 12 5 5L20 6",
  pen: "m3 21 3-11 10-4 3 3-4 10zM3 21l8-8m1.6-1A1.6 1.6 0 1 1 9.4 12a1.6 1.6 0 0 1 3.2 0ZM14 4l2-2 6 6-2 2z",
  split: "M3 4h18v16H3zM12 4v16",
  eye: "M2 12q10-15 20 0-10 15-20 0Zm13 0a3 3 0 1 1-6 0 3 3 0 1 1 6 0Z",
  external: "M14 3h7v7M21 3 11 13M10 5H4v15h15v-6",
  cloud: "M6 18a5 5 0 0 1 0-10 6.4 6.4 0 0 1 12.3 1 4.5 4.5 0 0 1 0 9M12 21V11m-4 4 4-4 4 4",
  heading: "M5 4v16M19 4v16M5 12h14",
  bold: "M7 4h6a4 4 0 0 1 0 8H7zm0 8h7a4 4 0 0 1 0 8H7z",
  italic: "M10 4h9M5 20h9M14.5 4 9.5 20",
  quote: "M10 6H4v7h5c0 3-1 4-4 5 5 0 5-4 5-7zm10 0h-6v7h5c0 3-1 4-4 5 5 0 5-4 5-7z",
  list: "M4 6h.1M4 12h.1M4 18h.1M9 6h12M9 12h12M9 18h12",
  code: "m7 7-5 5 5 5m10-10 5 5-5 5M14 4l-4 16",
  link: "m9 15 6-6m-4-2 2.5-2.5a4.4 4.4 0 0 1 6.2 6.2L17 13m-4 4-2.5 2.5a4.4 4.4 0 0 1-6.2-6.2L7 11",
  image: "M3 4h18v16H3zM3 18l5-5 4 4 5-6 4 5M10 9a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0Z",
  checklist: "M9 4h6v4H9zM8 6H5v16h14V6h-3M8 14l3 3 5-6",
  album: "M3 8h14v13H3zM7 4h14v13M3 18l5-5 4 4 2-2 3 3M13 12h.1",
  video: "M2 6h13v12H2zm13 4 7-4v12l-7-4z",
  sliders: "M3 7h3m6 0h9M3 17h9m6 0h3M12 7a3 3 0 1 1-6 0 3 3 0 1 1 6 0Zm6 10a3 3 0 1 1-6 0 3 3 0 1 1 6 0Z",
  calendar: "M4 5h16v16H4zM8 3v4m8-4v4M4 10h16",
  book: "M12 6Q8 3 2 4v15q6-1 10 2 4-3 10-2V4Q16 3 12 6v15",
  alert: "M12 3 2 20h20zM12 9v4m0 3h.1",
  sync: "M7 3v18m-4-4 4 4 4-4M17 21V3m-4 4 4-4 4 4",
  mobile: "M6 2h12v20H6zm5 17h2",
  focus: "M3 9V4h5m8 0h5v5M3 15v5h5m8 0h5v-5",
  trash: "M3 6h18m-15 0 1 15h10l1-15M9 6V3h6v3m-5 4v7m4-7v7",
  close: "M6 6l12 12M6 18 18 6",
};
function icon(name) {
  return '<svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="' + paths[name] + '"/></svg>';
}
for (const el of all("[data-icon]")) el.innerHTML = icon(el.dataset.icon);
for (const el of all("button[title]")) {
  el.title = keyName(el.title);
  if (!el.textContent.trim()) el.setAttribute("aria-label", el.title);
}
document.querySelector(".search kbd").textContent = keyName("⌘K");
$("quick-open").querySelector("kbd").textContent = keyName("⌘P");

let session, current;
let filter = "posts", ascending = false, busy = false, editing = false;
let dirty = false, changeId = 0, saving, saveTimer, previewTimer, previewId = 0;
let saveConflict = false;
const app = $("app");
const isNarrow = matchMedia("(max-width:985px)");

async function api(route, data, method = data === undefined ? "GET" : "POST") {
  const headers = {"X-Blogshow":"editor"};
  const upload = data instanceof File;
  if (!upload && data !== undefined) headers["Content-Type"] = "application/json";
  const response = await fetch("/api/" + route, {method, headers, body:upload ? data : JSON.stringify(data)});
  const result = await response.json();
  if (!response.ok || !result.ok) {
    const error = Error(result.error || "操作失败");
    error.conflict = response.status === 409;
    error.diskRevision = result.disk_revision;
    throw error;
  }
  return result;
}

let toastTimer;
function toast(message, undo = null) {
  const el = $("toast");
  el.querySelector("span").textContent = message;
  el.hidden = false;
  $("undo").hidden = !undo;
  $("undo").onclick = undo ? () => { el.hidden = true; undo(); } : null;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.hidden = true, undo ? 10000 : 5400);
}
$("dismiss").onclick = () => $("toast").hidden = true;
function report(error) {
  const form = (document.activeElement.closest("dialog[open]") || all("dialog[open]").at(-1))?.querySelector(".error");
  if (error.conflict && dirty && current && !document.querySelector("dialog[open]")) {
    offerDraftCopy();
  }
  else if (form) form.textContent = error.message;
  else if (!$("welcome").hidden) $("welcome-error").textContent = error.message;
  else toast(error.message);
}

// File transitions wait for all outstanding edits; a failed save leaves the old form intact.
async function run(action, flush = true) {
  if (busy) return;
  busy = true;
  document.body.classList.add("busy");
  const surface = document.querySelector("dialog[open]") || (session?.root && !$("app").hidden ? app : $("welcome"));
  // A dialog can close before loading the next file has finished.
  app.inert = true;
  surface.inert = true;
  try {
    if (flush) await save();
    await action();
  } catch (error) {
    report(error);
  } finally {
    surface.inert = false;
    app.inert = false;
    busy = false;
    document.body.classList.remove("busy");
  }
}
function show(id) {
  const dialog = $(id);
  const error = dialog.querySelector(".error");
  if (error) error.textContent = "";
  dialog.showModal();
  dialog.scrollTop = 0;
}
for (const el of all("[data-cancel]")) el.onclick = () => el.closest("dialog").close();
for (const el of all("dialog")) el.oncancel = event => { if (busy) event.preventDefault(); };

function ask({title, text = "", label = "", value = "", ok, danger = false, type = "text"}, action) {
  $("modal-compare").hidden = true;
  $("modal-title").textContent = title;
  $("modal-text").textContent = text;
  $("modal-label").textContent = label;
  $("modal-field").hidden = !label;
  const input = $("modal-input");
  input.type = type;
  input.required = !!label;
  input.pattern = type === "url" ? "https?://.+" : ".*";
  input.value = value;
  $("modal-ok").textContent = ok;
  $("modal-ok").className = danger ? "destructive" : "primary";
  $("modal-form").onsubmit = event => {
    event.preventDefault();
    const answer = input.value.trim();
    if (label && !answer) { report(Error("请填写" + label)); return; }
    $("modal").close();
    action(answer);
  };
  show("modal");
  if (label) input.select();
  else $("modal").querySelector("[data-cancel]").focus();
}

const library = $("library"), search = $("search");
const categoryFilter = $("filter-category"), tagFilter = $("filter-tag");
let keyboardPath, visibleItems = [];
let shelf = {starred:[], recent:[]}, shelfWrites = Promise.resolve();
function documents() { return [...session.posts, ...session.pages]; }
function applyShelf(next) {
  if (!next) return;
  const changed = JSON.stringify(shelf.starred) !== JSON.stringify(next.starred);
  shelf = next;
  if (changed) renderLibrary();
}
// Keep visits, explicit stars and clears in click order, independent of autosave.
function updateShelf(op, path) {
  const root = session.root;
  const request = shelfWrites.then(async () => {
    if (session?.root !== root) return;
    const result = await api("shelf", {op, path, root});
    if (session?.root === root) applyShelf(result);
  });
  shelfWrites = request.catch(() => {});
  return request;
}
$("quick-open").onclick = $("open-file").onclick = () => window.openSwitcher();
$("star-doc").onclick = async () => {
  if (!current) return;
  const star = $("star-doc");
  star.disabled = true;
  try { await updateShelf(shelf.starred.includes(current.path) ? "unstar" : "star", current.path); }
  catch (error) { report(error); }
  finally { star.disabled = false; }
};
function filterChoices(reset = false) {
  const docs = documents();
  function populate(select, label, values) {
    const previous = reset ? "" : select.value;
    const options = [...new Set(values.filter(Boolean))].sort((a,b) => a.localeCompare(b, "zh-CN"));
    select.replaceChildren(new Option(label, ""), ...options.map(value => new Option(value, value)));
    if (options.includes(previous)) select.value = previous;
  }
  populate(categoryFilter, "全部分类", docs.map(item => item.category));
  populate(tagFilter, "全部标签", docs.flatMap(item => item.tags));
}
function toggleFilters(open) {
  $("refinements").hidden = !open;
  $("filter-library").setAttribute("aria-expanded", open);
}
function renderLibrary(reveal = false) {
  const query = search.value.trim(), category = categoryFilter.value, tag = tagFilter.value;
  const filtered = !!(category || tag);
  const stars = new Set(shelf.starred);
  const docs = documents();
  const collection = {posts:session.posts, drafts:docs.filter(item => item.draft), pages:session.pages,
    starred:docs.filter(item => stars.has(item.path))};
  const active = stars.has(current?.path);
  $("star-doc").setAttribute("aria-pressed", active);
  $("star-doc").title = keyName((active ? "取消星标" : "星标文稿") + " (⌘D)");
  $("star-doc").setAttribute("aria-label", $("star-doc").title);
  for (const button of all("[data-filter]")) {
    const key = button.dataset.filter;
    $(key + "-count").textContent = collection[key].length;
    button.setAttribute("aria-pressed", !query && key === filter);
  }
  const {matches, excerpt, highlight} = libraryQuery(query);
  const items = (query ? docs : collection[filter]).filter(item =>
    (!category || item.category === category) && (!tag || item.tags.includes(tag)) && matches(item));
  items.sort((a,b) => (ascending ? -1 : 1) * b.date.localeCompare(a.date));
  visibleItems = items;
  $("open-batch").disabled = !items.some(item => !session.pages.includes(item));
  $("list-title").textContent = query || filtered ? "共 " + items.length + " 篇" :
    ascending ? "最早在前" : "最新在前";
  $("filter-library").classList.toggle("applied", filtered);
  $("sort").classList.toggle("ascending", ascending);
  $("sort").title = ascending ? "切换为日期降序" : "切换为日期升序";
  $("sort").setAttribute("aria-label", $("sort").title);

  const oldScroll = library.scrollTop;
  library.innerHTML = items.map(item => {
    const {text, term} = excerpt(item);
    return '<button class="item" data-path="' + escapeHTML(item.path) + '"' +
      (term ? ' data-term="' + escapeHTML(term) + '"' : '') +
      (item.path === current?.path ? ' aria-current="page"' : '') +
      (item.path === keyboardPath ? ' data-keyboard' : '') + '>' +
      '<strong>' + (stars.has(item.path) ? icon("star") : "") + highlight(item.title) + '</strong>' +
      (text ? '<small>' + highlight(text) + '</small>' : '') +
      '<time>' + (item.draft ? '<em>草稿</em>' : '') + ((query || filter === "starred") && session.pages.includes(item) ? '页面　' : '') +
      highlight(item.date).replaceAll("-", ".") + (item.category ? '　' + highlight(item.category) : '') + '</time></button>';
  }).join("");
  library.scrollTop = oldScroll;
  if (!items.length) {
    if (!query && !filtered && filter === "starred") {
      library.innerHTML = '<div class="no-result">还没有星标文稿<br><button>' +
        (current ? "为当前文稿加星" : "查看全部文章") + '</button></div>';
      library.querySelector("button").onclick = () => current ? $("star-doc").click() : setFilter("posts");
      return;
    }
    const label = query || filtered ? "没有匹配的文稿" : {posts:"还没有文章",pages:"还没有独立页面",drafts:"没有草稿"}[filter];
    library.innerHTML = '<div class="no-result">' + label + '<br><button>' +
      (query || filtered ? "清除条件" : filter === "pages" ? "新建页面" : "新建文章") + '</button></div>';
    library.querySelector("button").onclick = () => query || filtered ? setFilter(filter) : createDoc(filter === "pages");
  } else if (reveal) library.querySelector("[aria-current]")?.scrollIntoView({block:"nearest"});
}
function resetResults() {
  keyboardPath = null;
  library.scrollTop = 0;
  renderLibrary();
}
function resetFilters(next) {
  filter = next;
  search.value = categoryFilter.value = tagFilter.value = "";
  toggleFilters(false);
  keyboardPath = null;
  library.scrollTop = 0;
}
function setFilter(next) {
  resetFilters(next);
  renderLibrary();
}
for (const el of all("[data-filter]")) el.onclick = () => setFilter(el.dataset.filter);
$("filter-library").onclick = () => toggleFilters($("refinements").hidden);
$("clear-filters").onclick = () => {
  categoryFilter.value = tagFilter.value = "";
  toggleFilters(false);
  resetResults();
};
categoryFilter.onchange = tagFilter.onchange = resetResults;
search.oninput = resetResults;
search.onblur = () => {
  keyboardPath = null;
  library.querySelector("[data-keyboard]")?.removeAttribute("data-keyboard");
};
search.onkeydown = event => {
  if (event.isComposing || event.keyCode === 229) return;
  if (event.key === "Escape" && search.value) {
    event.preventDefault();
    event.stopPropagation();
    search.value = "";
    resetResults();
    return;
  }
  const selected = library.querySelector("[data-keyboard]");
  if (event.key === "Enter") {
    (selected || library.querySelector(".item"))?.click();
  } else if (event.key === "ArrowUp" || event.key === "ArrowDown") {
    event.preventDefault();
    const next = event.key === "ArrowDown" ? selected?.nextElementSibling || library.firstElementChild :
      selected?.previousElementSibling || library.lastElementChild;
    if (!next?.dataset.path) return;
    selected?.removeAttribute("data-keyboard");
    next.setAttribute("data-keyboard", "");
    keyboardPath = next.dataset.path;
    next.scrollIntoView({block:"nearest"});
  }
};
$("sort").onclick = () => { ascending = !ascending; resetResults(); };
library.onclick = event => {
  const item = event.target.closest("[data-path]");
  if (!item) return;
  const {path, term} = item.dataset;
  run(async () => {
    await openDoc(path);
    if (term) requestAnimationFrame(() => {
      if (current?.path === path) window.openDocumentFind(term);
    });
  });
};

function setSaveState(text, state = "clean") {
  $("save-state").textContent = text;
  $("save").dataset.state = state;
  $("save").querySelector("i").innerHTML = icon(state === "clean" ? "check" : state === "error" ? "alert" : "draft");
}
const positions = new Map();
let trail = new DocumentTrail();
function updateTravel() {
  for (const [id, step, label] of [["go-back",-1,"后退 (⌘[)"],["go-forward",1,"前进 (⌘])"]]) {
    const item = documents().find(item => item.path === trail.target(step));
    $(id).disabled = !item;
    $(id).title = (item ? item.title + " · " : "") + keyName(label);
  }
}
function travel(step) {
  const path = trail.target(step);
  if (path) run(() => openDoc(path, step));
}
$("go-back").onclick = () => travel(-1);
$("go-forward").onclick = () => travel(1);
function cursorPosition() {
  return {
    revision:current.revision, start:box.selectionStart, end:box.selectionEnd,
    top:box.scrollTop, preview:preview.contentDocument?.scrollingElement?.scrollTop || 0
  };
}
async function rememberWorkspace() {
  if (!current || !session?.root) return;
  const mode = app.classList.contains("focus") ? previousMode : app.dataset.mode;
  await api("workspace", {
    ...cursorPosition(), path:current.path, mode, split:preferredWidth,
    sync:pressed("sync"), phone:pressed("phone")
  }, "PUT");
}
async function boot(prefer, fragment = "") {
  const previousRoot = session?.root;
  await shelfWrites;
  session = await api("session");
  shelf = session.shelf || {starred:[], recent:[]};
  $("welcome-error").textContent = "";
  $("welcome").hidden = !!session.root;
  app.hidden = !session.root;
  if (!session.root) return;
  $("site-name").textContent = session.title;
  $("root-path").textContent = session.root;
  search.value = "";
  keyboardPath = null;
  toggleFilters(false);
  filterChoices(true);
  if (previousRoot !== session.root) {
    trail = new DocumentTrail();
    positions.clear();
    const state = session.workspace;
    preferredWidth = Math.max(32, Math.min(68, state?.split || 50));
    $("sync").setAttribute("aria-pressed", state?.sync ?? true);
    $("phone").setAttribute("aria-pressed", state?.phone ?? false);
    $("preview-pane").classList.toggle("mobile", pressed("phone"));
    setMode(["edit","read"].includes(state?.mode) ? state.mode : "split");
    layoutColumns();
    if (state) {
      prefer ??= state.path;
      positions.set(state.path, {...state, end:state.start});
    }
  }
  trail.prune(documents());
  // Opening from the welcome screen may follow an explicit library switch.
  if (previousRoot === null && !prefer) {
    const paths = new Set(documents().map(item => item.path));
    prefer = shelf.recent.find(path => paths.has(path));
  }
  const next = documents().find(item => item.path === prefer) || documents()[0];
  filter = session.pages.includes(next) ? "pages" : "posts";
  await openDoc(next?.path, 0, next?.path === prefer ? fragment : "");
}
async function openDoc(path, step = 0, fragment = "", loaded) {
  const doc = path ? loaded || await api("doc?path=" + encodeURIComponent(path)) : null;
  const visit = doc && current?.path !== path;
  if (current) positions.set(current.path, cursorPosition());
  if (doc) {
    const items = doc.is_page ? session.pages : session.posts;
    const index = items.findIndex(item => item.path === path);
    if (items[index]?.revision !== doc.revision) {
      const item = {...doc, summary:doc.excerpt};
      if (index < 0) items.push(item);
      else items[index] = item;
      filterChoices();
    }
  }
  if (doc && !visibleItems.some(item => item.path === path)) {
    resetFilters(doc.is_page ? "pages" : "posts");
  }
  trail.visit(path, step);
  updateTravel();
  window.closeDocumentFind?.();
  closeOutline();
  sectionJump = null;
  previewFragment = fragment;
  current = doc;
  dirty = false;
  saveConflict = false;
  $("external").hidden = true;
  clearTimeout(saveTimer);
  clearTimeout(previewTimer);
  previewId++;
  $("empty").hidden = !!doc;
  $("workspace").hidden = $("save").hidden = $("open-history").hidden = $("status").hidden = !doc;
  if (isNarrow.matches) app.classList.add("collapsed");
  layoutColumns();
  $("title").value = doc?.title || "";
  $("draft").checked = !!doc?.draft;
  box.value = doc?.body || "";
  const position = positions.get(path);
  const resume = doc && (position?.revision === doc.revision || (loaded && !visit)) ? position : null;
  box.setSelectionRange(resume?.start || 0, resume?.end || 0);
  box.scrollTop = resume?.top || 0;
  initialPreviewTop = resume?.preview || 0;
  renderLibrary(true);
  setSaveState("已保存");
  if (!doc) { $("preview").removeAttribute("srcdoc"); return; }
  if (visit) updateShelf("visit", path).catch(error => console.warn(error.message));
  $("filename").textContent = path.split("/").pop();
  $("open-file").title = path + keyName(" · 快速打开 (⌘P)");
  renderMeta();
  paint();
  await refreshPreview(true);
}
function renderMeta() {
  $("date-text").textContent = current.date;
  $("category-text").textContent = current.category;
  $("tags-text").textContent = current.tags.map(tag => "#" + tag).join("  ");
  $("metadata").title = [current.date,current.category,...current.tags].filter(Boolean).join(" · ") + "  点击编辑属性";
}
function markDirty() {
  if (!current) return;
  dirty = true;
  changeId++;
  if (!$("external").hidden && !saveConflict) {
    saveConflict = true;
    showExternalChange($("external-compare").hidden, $("external").dataset.revision);
  }
  if (saveConflict) setSaveState("有冲突", "error");
  else setSaveState("未保存", "dirty");
  clearTimeout(saveTimer);
  clearTimeout(previewTimer);
  previewId++;
  if (editing) return;
  if (!saveConflict) saveTimer = setTimeout(() => save().catch(report), 700);
  previewTimer = setTimeout(() => refreshPreview(), 230);
}
function windowDraft() {
  return {...current, title:$("title").value.trim() || "无标题", body:box.value, draft:$("draft").checked};
}
async function save() {
  clearTimeout(saveTimer);
  while (saving) await saving;
  if (!dirty || !current) return;
  if (editing) throw Error("请先完成当前输入");
  const version = changeId;
  const payload = windowDraft();
  setSaveState("保存中", "busy");
  saving = api("doc", payload, "PUT").then(data => {
    if (current?.path !== payload.path) return;
    current.revision = data.revision;
    saveConflict = false;
    $("external").hidden = true;
    if (data.history_warning) toast("正文已保存，但无法备份历史版本。"+data.history_warning);
    const items = current.is_page ? session.pages : session.posts;
    const index = items.findIndex(item => item.path === current.path);
    const previous = items[index];
    if (index < 0) items.push(data.item);
    else items[index] = data.item;
    const termsChanged = !previous || previous.category !== data.item.category ||
      JSON.stringify(previous.tags) !== JSON.stringify(data.item.tags);
    if (termsChanged) filterChoices();
    if (termsChanged || search.value || ["title", "summary", "draft", "date"].some(key => previous[key] !== data.item[key]))
      renderLibrary();
    if (changeId === version) {
      current = {...payload, revision:data.revision};
      dirty = false;
      setSaveState("已保存");
    }
  }).catch(error => {
    if (error.conflict) {
      saveConflict = true;
      clearTimeout(saveTimer);
      showExternalChange(error.diskRevision === null, error.diskRevision || "");
    }
    setSaveState(error.conflict ? "有冲突" : "保存失败", "error");
    throw error;
  }).finally(() => { saving = null; });
  await saving;
}
$("title").oninput = $("draft").onchange = markDirty;
for (const input of [box, $("title")]) {
  input.addEventListener("compositionstart", () => {
    editing = true;
    clearTimeout(saveTimer);
    clearTimeout(previewTimer);
    $("writing").classList.remove("styled");
  });
  input.addEventListener("compositionend", () => { editing = false; paint(); markDirty(); });
}
$("title").onkeydown = event => { if (event.key === "Enter" && !event.isComposing) box.focus(); };

// Keep the native textarea for undo, selection and IME. Highlight only when
// its wrapping matches the text underneath, with a plain fallback on long files.
function paint() {
  const source = box.value;
  const chars = [...source.replace(/\s/gu,"")].length;
  $("stats").textContent = chars.toLocaleString() + " 字　约 " + Math.max(1, Math.ceil(chars / 400)) + " 分钟";
  const layer = $("highlight");
  const style = $("writing").classList;
  style.remove("styled");
  if (editing || !source || source.length > 120000 || !box.clientWidth) return;
  const pattern = /(^#{1,6}[ \t].*$|^> .*$|^[ \t]*[-+*] |\*\*[^*\n]+\*\*)|(`[^`\n]*`)|(!?\[[^\]\n]*\]\([^\n]*?\))/gm;
  let html = "", start = 0;
  for (const match of source.matchAll(pattern)) {
    html += escapeHTML(source.slice(start,match.index));
    html += '<span class="' + (match[1] ? 'syntax' : match[2] ? 'literal' : 'link') + '">' + escapeHTML(match[0]) + '</span>';
    start = match.index + match[0].length;
  }
  layer.innerHTML = html + escapeHTML(source.slice(start)) + (source.endsWith("\n") ? "\u200b" : "");
  layer.style.width = box.clientWidth + "px";
  layer.scrollTop = box.scrollTop;
  style.toggle("styled", Math.abs(layer.scrollHeight - box.scrollHeight) < 2);
}
box.oninput = () => { sectionJump = null; closeOutline(); paint(); markDirty(); };
new ResizeObserver(paint).observe(box);

const preview = $("preview");
$("preview-label").title = $("source-hint").textContent = keyName("⌘单击定位原文");
const pressed = id => $(id).getAttribute("aria-pressed") === "true";
let sectionJump = null, initialPreviewTop = 0, previewFragment = "";
function revealSection() {
  if (!sectionJump || app.dataset.mode === "edit") return;
  const doc = preview.contentDocument;
  if (!doc) return;
  if (sectionJump.target) {
    const {target, offset} = sectionJump;
    if (target.isConnected) doc.scrollingElement.scrollTop += target.getBoundingClientRect().top - offset;
    return;
  }
  if (sectionJump.anchor !== undefined) {
    if (!sectionJump.anchor) doc.scrollingElement.scrollTop = 0;
    else anchorTarget(doc, sectionJump.anchor)?.scrollIntoView();
    return;
  }
  const heading = doc?.querySelector('#article [data-section="' + sectionJump.index + '"]');
  if (heading) doc.scrollingElement.scrollTop += heading.getBoundingClientRect().top - 20;
}
function syncScroll() {
  if (app.dataset.mode !== "split" || !pressed("sync")) return;
  if (sectionJump && Math.abs(box.scrollTop - sectionJump.top) < 1) return revealSection();
  sectionJump = null;
  const scroll = preview.contentDocument?.scrollingElement;
  if (!scroll || box.scrollHeight <= box.clientHeight) return;
  const progress = box.scrollTop / (box.scrollHeight - box.clientHeight);
  scroll.scrollTop = progress * (scroll.scrollHeight - scroll.clientHeight);
}
box.onscroll = () => { $("highlight").scrollTop = box.scrollTop; syncScroll(); };
$("sync").onclick = () => { $("sync").setAttribute("aria-pressed", !pressed("sync")); syncScroll(); };
$("phone").onclick = () => {
  $("phone").setAttribute("aria-pressed", !pressed("phone"));
  $("preview-pane").classList.toggle("mobile", pressed("phone"));
  requestAnimationFrame(syncScroll);
};

let previewData = null;
function setWarnings(warnings) {
  $("warnings").hidden = !warnings.length;
  $("warnings").querySelector("span").textContent = warnings.length + " 条提示";
  $("warnings").onclick = () => toast(warnings.join("\n"));
}
const sourceOffsets = new WeakMap();
// A change to one paragraph should not restart a video above or below it.
function patchArticle(article, html) {
  const template = article.ownerDocument.createElement("template");
  template.innerHTML = html;
  // Offsets shift after any insertion. Compare the visual markup first, then
  // attach the fresh offsets to both reused and newly inserted DOM nodes.
  const marker = "span[hidden][data-source]";
  const offsets = [...template.content.querySelectorAll(marker)].map(node => {
    const offset = Number(node.dataset.source);
    node.dataset.source = "";
    return offset;
  });
  // Keep linked pictures as ordinary links. Apply the same attributes before
  // diffing so the preview can retain previously loaded images and videos.
  for (const img of template.content.querySelectorAll("img[src]")) {
    if (img.closest("a,button")) continue;
    img.dataset.zoomable = "";
    img.tabIndex = 0;
    img.setAttribute("role", "button");
    img.setAttribute("aria-label", "放大查看" + (img.alt || "图片"));
  }
  const before = article.childNodes, after = template.content.childNodes;
  let first = 0, oldEnd = before.length, newEnd = after.length;
  while (first < oldEnd && first < newEnd && before[first].isEqualNode(after[first])) first++;
  while (oldEnd > first && newEnd > first && before[oldEnd-1].isEqualNode(after[newEnd-1])) {
    oldEnd--;
    newEnd--;
  }
  const next = before[oldEnd] || null;
  for (let i = oldEnd-1; i >= first; i--) before[i].remove();
  for (let i = first; i < newEnd; i++) article.insertBefore(after[first], next);
  article.querySelectorAll(marker).forEach((node,i) => sourceOffsets.set(node.parentElement, offsets[i]));
}
function editFromPreview(target) {
  if (busy || !current || editing) return;
  if (target.id === "headline") {
    if (app.dataset.mode === "read") setMode("split");
    return $("title").focus();
  }
  if (previewData?.body !== box.value) return toast("预览正在更新，请稍后再试");
  while (target && !sourceOffsets.has(target)) target = target.parentElement;
  const start = sourceOffsets.get(target);
  if (!Number.isInteger(start) || start < 0 || start > box.value.length)
    return toast("请点按正文中的段落、标题、列表或配图");
  const offset = target.getBoundingClientRect().top;
  window.closeDocumentFind();
  if (app.dataset.mode === "read") setMode("split");
  box.focus({preventScroll:true});
  window.revealDocumentRange(start);
  sectionJump = {target, offset, top:box.scrollTop};
  revealSection();
}
function updateFrame(reset) {
  const doc = preview.contentDocument;
  if (!doc?.getElementById("article") || !previewData || !current) return;
  const scroll = doc.scrollingElement.scrollTop;
  doc.getElementById("headline").textContent = $("title").value.trim() || "无标题";
  doc.getElementById("info").textContent = [current.date, current.category, $("draft").checked ? "草稿" : ""].filter(Boolean).join("　·　");
  patchArticle(doc.getElementById("article"), previewData.html);
  doc.scrollingElement.scrollTop = reset ? initialPreviewTop : scroll;
  if (previewFragment) {
    const fragment = previewFragment;
    previewFragment = "";
    revealAnchor(doc, fragment);
  } else if (sectionJump) revealSection();
  else if (reset) requestAnimationFrame(syncScroll);
}
async function articleLinks() {
  return (await api("links")).items;
}
function anchorTarget(doc, id) {
  const element = doc.getElementById(id);
  if (element || current.is_page) return element;
  // The built-in theme numbers level 2/3 headings when it generates a TOC.
  const section = /^section-([1-9]\d*)-*$/.exec(id);
  if (!section) return;
  const headings = doc.querySelectorAll("#article > h2, #article > h3");
  const heading = headings[Number(section[1]) - 1];
  if (headings.length < 3 || !heading || heading.id) return;
  let generated = "section-" + section[1];
  while (doc.getElementById(generated)) generated += "-";
  if (generated === id) return heading;
}
function revealAnchor(doc, fragment) {
  let id = fragment;
  try { id = decodeURIComponent(fragment); } catch {}
  if (id && !anchorTarget(doc, id)) return toast("没有找到对应的页内位置，可在浏览器中查看完整页面。");
  sectionJump = {anchor:id, top:box.scrollTop};
  revealSection();
}
function followLink(doc, href) {
  if (href.startsWith("#")) return revealAnchor(doc, href.slice(1));
  run(async () => {
    const destination = resolveArticle(await api("links"), current.path, href);
    if (!destination) return toast("请在「预览网站」中访问外部网址或其他页面。");
    const {path, fragment} = destination;
    if (path === current.path) return revealAnchor(doc, fragment);
    if (!documents().some(item => item.path === path)) return boot(path, fragment);
    await openDoc(path, 0, fragment);
  });
}
function showArticleImage(doc, target) {
  const images = [...doc.querySelectorAll("#article img[data-zoomable]")];
  const index = images.indexOf(target);
  if (index < 0 || busy) return;
  window.viewImages(images.map(img => ({
    url:img.currentSrc || img.src,
    label:img.closest(".media-block")?.querySelector(".caption")?.textContent || img.alt || img.title || "正文图片"
  })), index, {label:"定位原文", run:i => editFromPreview(images[i])});
}
function resetFrame() {
  preview.onload = () => {
    const doc = preview.contentDocument;
    if (!doc) return;
    doc.addEventListener("load", event => { if (event.target.tagName === "IMG") syncScroll(); }, true);
    doc.addEventListener("loadedmetadata", syncScroll, true);
    doc.addEventListener("pointerdown", closeOutline);
    doc.addEventListener("keydown", event => {
      if (["Enter"," "].includes(event.key) && event.target.matches?.("img[data-zoomable]")) {
        event.preventDefault();
        showArticleImage(doc, event.target);
      } else handleShortcut(event);
    });
    doc.addEventListener("wheel", () => { sectionJump = null; }, {passive:true});
    doc.addEventListener("click", event => {
      if (event.metaKey || event.ctrlKey) {
        event.preventDefault();
        return editFromPreview(event.target);
      }
      if (event.target.matches("img[data-zoomable]")) return showArticleImage(doc, event.target);
      const link = event.target.closest("a");
      if (!link) return;
      event.preventDefault();
      followLink(doc, link.getAttribute("href") || "");
    });
    updateFrame(true);
  };
  preview.srcdoc = `<!doctype html><html lang="zh-CN"><head>
    <meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="script-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'">
    <link rel="stylesheet" href="/theme.css">
    <style>
      html { font-size:16px } body { margin:0; -webkit-font-smoothing:antialiased }
      main.wrap { width:min(87%,700px); padding:30px 0 80px; margin:0 auto; overflow-wrap:anywhere }
      #headline { font:650 28px/1.45 'Songti SC','STSong',Georgia,serif; margin:0 }
      #info { margin:9px 0 24px; padding-bottom:16px; border-bottom:1px solid #8086a02b; color:var(--muted,#747b8c); font:12px/24px -apple-system,'PingFang SC',sans-serif }
      .post-body { font-size:16px; line-height:1.9 }
      .post-body h2 { font-size:1.3em; margin-top:1.5em }
      .post-body img, .post-body video { max-width:100% }
      .post-body img[data-zoomable] { cursor:zoom-in }
      .post-body [hidden][data-source] { display:none !important }
      .post-body img[data-zoomable]:focus-visible { outline:2px solid #768dff; outline-offset:3px }
      .post-body:empty:before { content:'正文预览会显示在这里'; color:var(--muted,#747b8c); font-size:14px }
      @media(max-width:450px) { main.wrap { width:88% } #headline { font-size:25px } }
    </style></head><body><main class="wrap"><h1 id="headline"></h1><p id="info"></p><article id="article" class="post-body"></article></main></body></html>`;
}
async function refreshPreview(reset = false) {
  if (!current) return;
  const id = ++previewId;
  if (reset) {
    previewData = null;
    resetFrame();
    setWarnings([]);
  }
  if (app.dataset.mode === "edit") return;
  try {
    const body = box.value;
    const result = await api("preview", {path:current.path,slug:current.slug,body});
    if (id !== previewId) return;
    previewData = {...result, body};
    setWarnings(result.warnings);
    updateFrame(reset);
  } catch (error) {
    if (id === previewId) setWarnings(["预览失败，" + error.message]);
  }
}

const outline = $("outline"), outlineButton = $("outline-button");
let outlineId = 0;
function closeOutline() {
  if (outline.hidden) return;
  outline.hidden = true;
  outlineButton.setAttribute("aria-expanded", "false");
  outlineId++;
}
function goToSection(heading, index) {
  closeOutline();
  window.closeDocumentFind();
  if (app.dataset.mode !== "read") {
    box.focus({preventScroll:true});
    window.revealDocumentRange(heading.offset);
  } else box.setSelectionRange(heading.offset, heading.offset);
  sectionJump = {index, top:box.scrollTop};
  revealSection();
}
async function toggleOutline() {
  if (!current) return;
  if (!outline.hidden) return closeOutline();
  const id = ++outlineId;
  outlineButton.setAttribute("aria-expanded", "true");
  outline.hidden = false;
  outline.textContent = "";
  const {headings} = await api("outline", {body:box.value});
  if (id !== outlineId) return;
  if (!headings.length) {
    outline.innerHTML = '<p>还没有章节标题</p><small>在正文中输入「## 标题」即可添加章节。</small>';
    outlineButton.focus();
    return;
  }
  const base = headings.reduce((min, h) => Math.min(min, h.level), 6);
  const active = app.dataset.mode === "read" ?
    [...(preview.contentDocument?.querySelectorAll("#article [data-section]") || [])].filter(node => node.getBoundingClientRect().top <= 32).length - 1 :
    headings.filter(h => h.offset <= box.selectionStart).length - 1;
  for (const [index, heading] of headings.entries()) {
    const button = document.createElement("button");
    button.style.paddingLeft = (10 + 13 * (heading.level - base)) + "px";
    button.title = heading.title || "无标题";
    button.innerHTML = "<small>H" + heading.level + "</small><span>" + escapeHTML(button.title) + "</span>";
    if (index === active) button.setAttribute("aria-current", "location");
    button.onclick = () => goToSection(heading, index);
    outline.append(button);
  }
  (outline.querySelector("[aria-current]") || outline.firstElementChild).focus();
}
outlineButton.onclick = () => toggleOutline().catch(error => { closeOutline(); report(error); });
document.addEventListener("pointerdown", event => {
  if (!event.target.closest("#outline-button, #outline")) closeOutline();
});
document.addEventListener("focusin", event => {
  if (!event.target.closest("#outline-button, #outline")) closeOutline();
});
outline.onkeydown = event => {
  const active = document.activeElement;
  const target = {
    ArrowDown:active.nextElementSibling || outline.firstElementChild,
    ArrowUp:active.previousElementSibling || outline.lastElementChild,
    Home:outline.firstElementChild, End:outline.lastElementChild
  }[event.key];
  if (target?.focus) { event.preventDefault(); target.focus(); }
};

const splitter = $("splitter"), workspace = $("workspace");
let preferredWidth = 50;
function layoutColumns(requested) {
  const width = workspace.clientWidth;
  if (!width) return;
  const min = Math.max(32, Math.ceil(35600 / width));
  const max = Math.min(68, Math.floor(100 - 30800 / width));
  const percent = Math.max(min, Math.min(max, Math.round(requested ?? preferredWidth)));
  if (requested !== undefined) preferredWidth = percent;
  workspace.style.setProperty("--editor-width", percent + "%");
  splitter.setAttribute("aria-valuemin", min);
  splitter.setAttribute("aria-valuemax", max);
  splitter.setAttribute("aria-valuenow", percent);
  splitter.setAttribute("aria-valuetext", percent + "%");
}
new ResizeObserver(() => layoutColumns()).observe(workspace);
splitter.onpointerdown = event => {
  if (!event.isPrimary || event.button !== 0) return;
  splitter.setPointerCapture(event.pointerId);
  workspace.classList.add("resizing");
};
splitter.onpointermove = event => {
  if (!splitter.hasPointerCapture(event.pointerId)) return;
  const area = workspace.getBoundingClientRect();
  layoutColumns(100 * (event.clientX - area.left) / area.width);
};
splitter.onlostpointercapture = () => {
  workspace.classList.remove("resizing");
  requestAnimationFrame(syncScroll);
};
splitter.ondblclick = () => layoutColumns(50);
splitter.onkeydown = event => {
  const width = Number(splitter.getAttribute("aria-valuenow"));
  const value = {ArrowLeft:width-2, ArrowRight:width+2, Home:0, End:100, Enter:50}[event.key];
  if (typeof value !== "number") return;
  event.preventDefault();
  layoutColumns(value);
  requestAnimationFrame(syncScroll);
};

function setMode(mode) {
  if (mode === "read") window.closeDocumentFind?.();
  app.dataset.mode = mode;
  for (const button of all(".bar .modes button")) button.setAttribute("aria-pressed", mode === button.dataset.mode);
  if (mode !== "edit") refreshPreview();
}
for (const button of all(".bar .modes button")) button.onclick = () => setMode(button.dataset.mode);
function toggleSidebar() { app.classList.toggle("collapsed"); }
$("toggle-side").onclick = $("shade").onclick = toggleSidebar;
isNarrow.onchange = () => app.classList.toggle("collapsed", isNarrow.matches);
let previousMode = "split";
function focusMode() {
  if (!current) return;
  if (app.classList.toggle("focus")) {
    previousMode = app.dataset.mode;
    setMode("edit");
    box.focus();
  } else setMode(previousMode);
  $("focus").querySelector("span").textContent = app.classList.contains("focus") ? "退出专注" : "专注模式";
}
$("focus").onclick = focusMode;

// execCommand preserves the platform undo stack for text insertions.
function insert(text, skip = text.length, length = 0, start = box.selectionStart, end = box.selectionEnd) {
  box.focus();
  box.setSelectionRange(start, end);
  if (!document.execCommand("insertText", false, text)) {
    box.setRangeText(text, start, end, "end");
    box.oninput();
  }
  box.setSelectionRange(start + skip, start + skip + length);
}
function format(kind) {
  const start = box.selectionStart, end = box.selectionEnd;
  const selected = box.value.slice(start,end);
  const prefix = {heading:"## ", quote:"> ", list:"- "}[kind];
  if (prefix) {
    const from = start ? box.value.lastIndexOf("\n", start-1) + 1 : 0;
    const next = box.value.indexOf("\n", selected ? end - 1 : end);
    const to = next < 0 ? box.value.length : next;
    const lines = box.value.slice(from,to).split("\n");
    const remove = lines.every(line => line.startsWith(prefix));
    const text = lines.map(line => remove ? line.slice(prefix.length) : prefix + line).join("\n");
    const offset = remove ? -prefix.length : prefix.length;
    const a = Math.max(0,start - from + offset);
    insert(text, a, selected ? Math.max(0, end - from + offset * lines.length - a) : 0, from, to);
    return;
  }
  if (kind === "link") return window.openLinkDialog();
  const fence = kind === "code" && selected.includes("\n");
  const token = {bold:"**", italic:"*", code:"`"}[kind];
  const left = fence ? "```\n" : token, right = fence ? "\n```" : token;
  if (start >= left.length && box.value.slice(start-left.length,start) === left && box.value.slice(end,end+right.length) === right)
    insert(selected,0,selected.length,start-left.length,end+right.length);
  else insert(left+selected+right, left.length,selected.length);
}
for (const el of all("[data-format]")) el.onclick = () => format(el.dataset.format);

function uploadFiles(list) {
  const files = [...list];
  if (!current || !files.length || busy) return;
  const start = box.selectionStart, end = box.selectionEnd;
  run(async () => {
    const inserted = [], skipped = [];
    let reused = 0;
    for (const [index, file] of files.entries()) {
      try {
        if (file.size > 80*1024*1024) throw Error("超过 80 MB，请改用外链");
        toast("正在导入 " + (files.length > 1 ? (index+1) + "/" + files.length + "　" : "") + file.name);
        const result = await api("upload?name=" + encodeURIComponent(file.name), file);
        inserted.push(result.markdown);
        if (result.reused) reused++;
      } catch (error) {
        skipped.push(file.name + " · " + error.message);
      }
    }
    $("toast").hidden = true;
    if (inserted.length) {
      app.inert = false;
      insert(inserted.join(""), undefined, 0, start, end);
    }
    if (reused || skipped.length || inserted.length > 1) {
      const counts = ["已插入 " + inserted.length + " 个文件"];
      if (reused) counts.push("复用 " + reused + " 个已有文件");
      if (skipped.length) counts.push("跳过 " + skipped.length + " 个");
      toast([counts.join("，"), ...skipped].join("\n"));
    }
  },false);
}
for (const kind of ["image","video"]) {
  const file = $("file-" + kind);
  $("insert-" + kind).onclick = () => file.click();
  file.onchange = () => { uploadFiles(file.files); file.value = ""; };
}
box.onpaste = event => {
  if (event.clipboardData.files.length) {
    event.preventDefault();
    uploadFiles(event.clipboardData.files);
  }
};
document.addEventListener("dragover", event => {
  if (!event.dataTransfer.types.includes("Files")) return;
  event.preventDefault();
  $("writing").classList.toggle("drop", event.target === box);
});
box.ondragleave = () => $("writing").classList.remove("drop");
document.addEventListener("drop", event => {
  event.preventDefault();
  $("writing").classList.remove("drop");
  if (event.target === box) uploadFiles(event.dataTransfer.files);
});

function createDoc(page) {
  ask({title:page ? "新建页面" : "新建文章", label:"标题", ok:"创建",
    text:page ? "独立页面默认显示在网站导航栏。" : "新文章先存为草稿，取消勾选「草稿」后才能发布。"},
    title => run(async () => {
      const result = await api("new", {title,page});
      if (app.dataset.mode === "read") setMode("edit");
      await boot(result.path);
      requestAnimationFrame(() => box.focus());
    }));
}
$("new-post").onclick = $("empty-create").onclick = () => createDoc(false);
$("new-page").onclick = () => createDoc(true);
function parseTags(text) {
  return [...new Set(text.split(/[,，]/).map(tag => tag.trim()).filter(Boolean))];
}
function categoryOptions() {
  const names = [...new Set(session.posts.map(item => item.category).filter(Boolean))];
  $("categories").replaceChildren(...names.sort((a,b) => a.localeCompare(b, "zh-CN")).map(value => new Option(value)));
}
$("properties").onclick = $("metadata").onclick = () => {
  $("date").value = current.date;
  $("category").value = current.category;
  $("tags").value = current.tags.join(", ");
  $("summary").value = current.summary;
  $("cover-field").hidden = current.is_page;
  $("cover").value = current.cover || "";
  $("nav").checked = current.nav;
  $("nav-field").hidden = !current.is_page;
  $("doc-path").textContent = current.path;
  categoryOptions();
  show("details");
};
$("details-form").onsubmit = event => {
  event.preventDefault();
  Object.assign(current, {
    cover:$("cover").value.trim(), date:$("date").value, category:$("category").value.trim(), summary:$("summary").value.trim(),
    tags:parseTags($("tags").value), nav:$("nav").checked
  });
  $("details").close();
  renderMeta();
  markDirty();
  save().catch(report);
};
function restoreDoc(id, kind) {
  return run(async () => {
    const result = await api("restore", {id, kind});
    $("trash").close();
    await boot(result.path);
    toast(result.renamed ? "同名文件已保留，文稿恢复至 " + result.path : "已恢复文稿");
  });
}
$("open-trash").onclick = () => run(async () => {
  const {items} = await api("trash");
  const list = $("trash-list");
  list.replaceChildren();
  $("toast").hidden = true;
  $("trash").querySelector(".hint").hidden = !items.length;
  if (!items.length) list.innerHTML = '<p class="no-result">回收站里还没有文稿</p>';
  for (const item of items) {
    const row = document.createElement("div");
    const when = new Date(item.deleted_at).toLocaleString("zh-CN", {dateStyle:"medium", timeStyle:"short"});
    const kind = item.kind === "page" ? "独立页面" : "文章";
    row.className = "trash-row";
    row.innerHTML = '<div class="grow"><strong></strong><small></small><small></small></div>' +
      (item.legacy ? '<select aria-label="恢复为"><option value="post">文章</option><option value="page">独立页面</option></select>' : "") +
      '<button type="button" class="btn">恢复</button>';
    const title = row.querySelector("strong"), [path, date] = row.querySelectorAll("small");
    title.title = title.textContent = item.title;
    path.title = path.textContent = item.legacy ? item.path.split("/").pop() : item.path;
    date.textContent = item.legacy ? "旧版文件 · 修改于 " + when : kind + " · 删除于 " + when;
    const select = row.querySelector("select");
    if (select) select.value = item.kind;
    const restore = row.querySelector("button");
    restore.setAttribute("aria-label", "恢复 " + item.title);
    restore.onclick = () => restoreDoc(item.id, select?.value);
    list.append(row);
  }
  show("trash");
});
$("delete-doc").onclick = () => {
  $("details").close();
  ask({title:"移到回收站？", text:"《" + ($("title").value || "无标题") + "》可在文库底部的回收站恢复。图片和视频会保留在原处。",
    ok:"移入回收站", danger:true}, () => run(async () => {
      const query = new URLSearchParams({path:current.path,revision:current.revision});
      const {id} = await api("doc?" + query, undefined, "DELETE");
      const items = [...library.querySelectorAll(".item")];
      const index = items.findIndex(row => row.dataset.path === current.path);
      const next = items[index+1] || items[index-1];
      await boot(next?.dataset.path);
      toast("文稿已移入回收站", () => restoreDoc(id));
    }));
};


async function settings(message) {
  const data = await api("settings");
  const form = $("settings-form");
  for (const {name} of form.elements) {
    if (name) form.elements[name].value = data[name] ?? "";
  }
  if (["http://127.0.0.1:8080", "https://yourname.github.io"].includes(data.url)) form.elements.url.value = "";
  $("publishing").open = !!message;
  $("root-path").title = session.root;
  show("settings");
  if (message) {
    form.querySelector(".error").textContent = message;
    form.elements[form.elements.url.value ? "repository" : "url"].focus();
    $("settings").scrollTop = $("settings").scrollHeight;
  }
}
$("open-settings").onclick = () => settings().catch(report);
$("settings-form").onsubmit = event => {
  event.preventDefault();
  const data = Object.fromEntries(new FormData(event.target));
  for (const key in data) data[key] = data[key].trim();
  if (!data.title) { report(Error("请填写博客名称")); return; }
  data.builtin_theme = data.builtin_theme === "true";
  data.per_page = Number(data.per_page);
  data.branch ||= "main";
  run(async () => {
    await api("settings",data,"PUT");
    $("settings").close();
    $("site-name").textContent = session.title = data.title;
    await refreshPreview(true);
    toast("站点设置已保存");
  });
};
function previewSite(path) {
  run(async () => {
    toast("正在生成本地预览…");
    const result = await api("preview-site",{path});
    toast(path ? "已在浏览器打开当前文稿的本地预览" : "预览包含草稿，已在浏览器打开 " + result.url);
  });
}
$("preview-site").onclick = () => previewSite();
$("preview-doc").onclick = () => { if (current) previewSite(current.path); };
$("switch-blog").onclick = () => run(async () => {
  await shelfWrites;
  await api("close",{});
  $("resume-title").textContent = session.title;
  $("resume-path").textContent = session.root;
  $("resume").hidden = false;
  $("toast").hidden = true;
  closeOutline();
  window.closeDocumentFind?.();
  positions.clear();
  visibleItems = [];
  previewData = null;
  current = null;
  previewId++;
  preview.removeAttribute("srcdoc");
  session = null;
  await boot();
});
const chooseFolder = async () => (await api("pick-folder",{})).path;
async function openBlog(path) {
  if (!path) return;
  await api("open",{path});
  await boot();
}
$("resume").onclick = () => run(() => openBlog($("resume-path").textContent));
$("open-blog").onclick = () => run(async () => openBlog(await chooseFolder()));
$("create-start").onclick = () => show("create");
$("create-form").onsubmit = event => {
  event.preventDefault();
  const data = Object.fromEntries(new FormData(event.target));
  if (!data.title.trim()) { report(Error("请填写博客名称")); return; }
  run(async () => {
    const path = await chooseFolder();
    if (!path) return;
    await api("create", {...data,path});
    $("create").close();
    event.target.reset();
    await boot();
  });
};
function importSite(value = "") {
  if (["http://127.0.0.1:8080", "https://yourname.github.io"].includes(value)) value = "";
  ask({title:"从 MWeb 导入",text:"从归档下载文章和媒体，已导入的文章会跳过。单个媒体超过 30 MB 时保留原链接。",label:"站点地址",type:"url",value,
    ok:session?.root ? "导入到当前博客" : "选择文件夹并导入"}, url => run(async () => {
      if (!session?.root) {
        const path = await chooseFolder();
        if (!path) return;
        try { await api("create",{path,url,title:"我的博客",subtitle:""}); }
        catch (error) {
          if (!error.message.includes("已经有博客")) throw error;
          await api("open",{path});
        }
        await boot();
      }
      app.inert = true;
      $("import-site").disabled = true;
      setSaveState("正在导入…","busy");
      try {
        const result = await api("import",{url});
        await boot(current?.path);
        toast(result.message);
      } finally {
        setSaveState("已保存");
        $("import-site").disabled = false;
        app.inert = false;
      }
    }));
}
$("import-start").onclick = () => importSite();
$("import-site").onclick = () => api("settings").then(data => importSite(data.url)).catch(report);

const shortcuts = [
  ["快速打开","⌘P", () => window.openSwitcher()],
  ["星标或取消星标","⌘D", () => $("star-doc").click()],
  ["刷新文库","⌘R", () => $("refresh-library").click()],
  ["新建文章","⌘N", () => createDoc(false)],
  ["新建独立页面","⌘⇧N", () => createDoc(true)],
  ["保存","⌘S", () => $("save").click()],
  ["搜索文库","⌘K", () => {
    if (app.classList.contains("focus")) focusMode();
    app.classList.remove("collapsed");
    $("search").focus();
    $("search").select();
  }],
  ["文稿大纲","⌘⇧O", () => outlineButton.click()],
  ["插入链接","⌘⇧K", () => { if (current) format("link"); }],
  ["媒体库","⌘⇧M", () => { if (current) $("open-assets").click(); }],
  ["后退","⌘[", () => travel(-1)],
  ["前进","⌘]", () => travel(1)],
  ["在浏览器预览当前文稿","⌘⇧P", () => $("preview-doc").click()],
  ["显示或隐藏文库","⌘\\", toggleSidebar],
  ["编辑","⌘1", () => setMode("edit")],
  ["分栏","⌘2", () => setMode("split")],
  ["预览","⌘3", () => setMode("read")],
  ["专注写作","⌘⇧F", focusMode],
  ["粗体","⌘B", () => format("bold")],
  ["斜体","⌘I", () => format("italic")]
];
$("shortcuts").onclick = () => {
  const entries = [...shortcuts, ["从预览定位原文", "⌘单击"]];
  $("key-list").innerHTML = entries.map(([label,key]) => '<dt>' + label + '</dt><dd><kbd>' + keyName(key) + '</kbd></dd>').join("");
  show("help");
};
function handleShortcut(event) {
  if (busy || app.hidden || event.isComposing || event.keyCode === 229 || document.querySelector("dialog[open]")) return;
  const focus = app.classList.contains("focus");
  if (event.key === "Escape") {
    if (!outline.hidden) { closeOutline(); outlineButton.focus(); }
    else if (focus) focusMode();
    else if (isNarrow.matches) app.classList.add("collapsed");
    return;
  }
  if (!(event.metaKey || event.ctrlKey) || event.altKey) return;
  const key = "⌘" + (event.shiftKey ? "⇧" : "") + event.key.toUpperCase();
  const shortcut = shortcuts.find(row => row[1] === key);
  if (!shortcut || (["⌘I","⌘B"].includes(key) && event.target !== box)) return;
  event.preventDefault();
  if (focus && ["⌘1","⌘2","⌘3","⌘\\"].includes(key)) focusMode();
  if (key === "⌘F" && event.currentTarget !== document)
    window.openDocumentFind(preview.contentWindow.getSelection()?.toString() || undefined);
  else shortcut[2]();
}
document.addEventListener("keydown", handleShortcut);

window.finishEditing = async () => {
  if (busy) { toast("请等待当前操作完成"); return; }
  if ($("viewer")?.open) { $("viewer").close(); return; }
  if (document.querySelector("dialog[open]")) {
    if ($("help").open || $("trash").open || $("versions").open || $("preflight").open ||
        $("switcher")?.open || $("compare-file").open ||
        ($("assets")?.open && !$("details").open)) {
      if ($("modal").open) { report(Error("请先完成或取消当前操作。")); return; }
      document.querySelector("dialog[open]").close();
    }
    else report(Error("请先完成或取消当前操作。"));
    return;
  }
  app.inert = true;
  try {
    await save();
    // View preferences are optional. A failed write here must never cause a
    // "discard changes" prompt after the document itself was saved.
    await rememberWorkspace().catch(error => console.warn(error.message));
    await shelfWrites;
    window.ipc.postMessage("saved-exit");
  } catch (error) {
    app.inert = false;
    ask({title:"修改尚未保存",text:error.message + "\n直接退出会丢失未保存的内容。",ok:"放弃修改并退出",danger:true},
      () => window.ipc.postMessage("saved-exit"));
  }
};

app.classList.toggle("collapsed", isNarrow.matches);
setMode("split");
boot().catch(error => { $("welcome").hidden = false; app.hidden = true; report(error); });
