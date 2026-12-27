"use strict";

(() => {
  const fold = value => value.normalize().toLowerCase();
  function switcherRows(docs, shelf, query) {
    const phrase = fold(query.trim());
    const words = [...new Set(phrase.split(/\s+/).filter(Boolean))];
    const stars = new Map(shelf.starred.map((path,i) => [path,i]));
    const recent = new Map(shelf.recent.map((path,i) => [path,i]));
    const rows = [];
    for (const doc of docs) {
      const group = stars.has(doc.path) ? 0 : recent.has(doc.path) ? 1 : 2;
      const order = stars.get(doc.path) ?? recent.get(doc.path) ?? 0;
      let score = 0;
      if (phrase) {
        const title = fold(doc.title), path = fold(doc.path);
        const meta = fold([doc.category,doc.date,...doc.tags.map(tag => "#" + tag)].join(" "));
        if (!words.every(word => title.includes(word) || path.includes(word) || meta.includes(word))) continue;
        // Prioritize an exact name, then a title prefix, then individual
        // words in the title, file path and metadata. Don't scan the body.
        score = title === phrase || path === phrase ? -2 : title.startsWith(phrase) ? -1 :
          words.reduce((sum,word) => sum + (title.includes(word) ? 0 : path.includes(word) ? 1 : 2), 0);
      }
      rows.push({doc,group,order,score});
    }
    return rows.sort((a,b) => a.score - b.score || a.group - b.group || a.order - b.order ||
      b.doc.date.localeCompare(a.doc.date));
  }
  if (typeof module !== "undefined") { module.exports = {switcherRows}; return; }

  const dialog = document.createElement("dialog");
  dialog.id = "switcher";
  dialog.setAttribute("aria-labelledby","switcher-title");
  dialog.innerHTML = `
    <header>
      <h2 id="switcher-title">快速打开</h2>
      <div class="grow"></div>
      <button id="switcher-clear" title="清除当前博客的最近打开记录">清除最近记录</button>
      <button id="switcher-close" class="icon-btn" title="关闭 (Esc)" aria-label="关闭快速打开">${icon("close")}</button>
    </header>
    <label>${icon("search")}
      <input id="switcher-query" type="search" placeholder="搜索标题、路径、分类或标签" maxlength="250" spellcheck="false"
        role="combobox" aria-label="搜索文稿" aria-controls="switcher-list" aria-expanded="true" aria-autocomplete="list"
        aria-haspopup="grid" autocomplete="off" autofocus>
    </label>
    <div id="switcher-list" role="grid" aria-label="文稿"></div>
    <p id="switcher-empty" hidden></p>
    <p class="error" role="alert"></p>
    <footer>
      <span id="switcher-count" role="status"></span>
      <div class="grow"></div>
      <span><kbd>↑ ↓</kbd> 选择</span><span><kbd>↵</kbd> 打开</span>
      <span><kbd>${keyName("⌘D")}</kbd> 星标</span><span><kbd>Esc</kbd> 关闭</span>
    </footer>`;
  document.body.append(dialog);
  const query = $("switcher-query"), list = $("switcher-list"), clear = $("switcher-clear");
  const empty = $("switcher-empty"), labels = ["星标","最近打开","其他文稿"];
  let rows = [], nodes = [], selected = -1, composing = false;

  function select(index) {
    if (!nodes[index]) return;
    if (nodes[selected]) {
      nodes[selected].setAttribute("aria-selected","false");
      nodes[selected].querySelector("button").tabIndex = -1;
    }
    selected = index;
    const row = nodes[index];
    row.setAttribute("aria-selected","true");
    row.querySelector("button").tabIndex = 0;
    query.setAttribute("aria-activedescendant",row.id);
    row.scrollIntoView({block:"nearest"});
  }
  function render(prefer) {
    if (!dialog.open) return;
    const value = query.value.trim().normalize();
    const search = libraryQuery(value);
    const highlight = text => search.highlight(text.normalize());
    // Reflect the current title immediately, even during the autosave delay.
    const docs = documents().map(doc => dirty && doc.path === current?.path ?
      {...doc, title:$("title").value.trim() || "无标题", draft:$("draft").checked} : doc);
    rows = switcherRows(docs,shelf,value);
    const pages = new Set(session.pages.map(page => page.path));
    let lastGroup = -1;
    list.innerHTML = rows.map(({doc,group},index) => {
      const active = doc.path === current?.path, page = pages.has(doc.path), starred = group === 0;
      const heading = !value && lastGroup !== group ?
        '<div class="switcher-group" aria-hidden="true">' + (group === 2 && index === 0 ? "全部文稿" : labels[group]) + '</div>' : "";
      lastGroup = group;
      const action = starred ? "取消星标" : "添加星标";
      const meta = [doc.category,...doc.tags.map(tag => "#" + tag)].filter(Boolean).join("  ");
      const detail = [meta,doc.path].filter(Boolean).join("　·　");
      return heading + '<div class="switcher-item" role="row" aria-selected="false" data-index="' + index +
        '" id="switcher-item-' + index + '" data-path="' + escapeHTML(doc.path) + '"' + (active ? ' aria-current="page"' : '') + '>' +
        '<div role="gridcell" title="' + escapeHTML(doc.path) + '">' + icon(page ? "page" : "files") +
        '<div class="switcher-copy"><div><strong>' + highlight(doc.title) + '</strong>' +
        (page ? '<span>页面</span>' : '') + (doc.draft ? '<em>草稿</em>' : '') + (active ? '<span>当前</span>' : '') +
        '</div><small>' + highlight(detail) + '</small></div>' +
        '<time>' + highlight(doc.date) + '</time></div>' +
        '<div role="gridcell"><button class="switcher-star" tabindex="-1" title="' + action +
        '" aria-label="' + action + ' ' + escapeHTML(doc.title) + '" aria-pressed="' + starred + '">' + icon("star") +
        '</button></div></div>';
    }).join("");
    nodes = [...list.querySelectorAll(".switcher-item")];
    selected = -1;
    query.removeAttribute("aria-activedescendant");
    list.hidden = !rows.length;
    empty.hidden = !!rows.length;
    empty.textContent = docs.length ? "没有匹配的文稿" : "文库里还没有文稿";
    clear.hidden = !shelf.recent.length;
    $("switcher-count").textContent = (value ? "找到 " : "共 ") + rows.length + " 篇";
    list.scrollTop = 0;
    // With no query, Return switches away from the current document.
    const first = rows.findIndex(({doc}) => prefer ? doc.path === prefer : !!value || doc.path !== current?.path);
    select(Math.max(0,first));
  }
  async function change(op,path) {
    if (busy || composing) return;
    dialog.querySelector(".error").textContent = "";
    await run(async () => {
      await updateShelf(op,path);
      render(path);
    },false);
    if (dialog.open) query.focus({preventScroll:true});
  }
  function toggleStar(index) {
    if (!rows[index]) return;
    const {doc,group} = rows[index];
    change(group === 0 ? "unstar" : "star",doc.path);
  }
  async function open(index) {
    if (busy || composing || !rows[index]) return;
    const path = rows[index].doc.path;
    dialog.close();
    if (path !== current?.path) await run(() => openDoc(path));
    if (path === current?.path && !document.querySelector("dialog[open]"))
      (app.dataset.mode === "read" ? preview : box).focus({preventScroll:true});
  }
  window.openSwitcher = () => {
    if (!session?.root || busy || editing || document.querySelector("dialog[open]")) return;
    composing = false;
    query.value = "";
    show(dialog.id);
    render();
    query.focus({preventScroll:true});
  };
  clear.onclick = () => change("clear");
  $("switcher-close").onclick = () => dialog.close();
  list.onclick = event => {
    const row = event.target.closest(".switcher-item");
    if (!row || busy || composing) return;
    const index = Number(row.dataset.index);
    if (event.target.closest(".switcher-star")) toggleStar(index);
    else open(index);
  };
  query.addEventListener("compositionstart", () => { composing = true; });
  query.addEventListener("compositionend", () => { composing = false; render(); });
  query.oninput = event => { if (!composing && !event.isComposing) render(); };
  dialog.onkeydown = event => {
    if (busy || composing || event.isComposing || event.keyCode === 229) return;
    const shortcut = (event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey;
    if (shortcut && event.key.toLowerCase() === "d") {
      event.preventDefault();
      if (!event.repeat) toggleStar(selected);
    } else if (shortcut && event.key.toLowerCase() === "p") {
      event.preventDefault();
      query.select();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      dialog.close();
    } else if (event.key === "Enter" && event.target === query) {
      event.preventDefault();
      open(selected);
    } else if (rows.length && ["ArrowUp","ArrowDown"].includes(event.key)) {
      event.preventDefault();
      query.focus({preventScroll:true});
      select((selected + (event.key === "ArrowUp" ? -1 : 1) + rows.length) % rows.length);
    }
  };
  dialog.oncancel = event => { if (composing || busy) event.preventDefault(); };
  dialog.onclose = () => {
    if (dialog.open) return;
    rows = [];
    nodes = [];
    list.replaceChildren();
    query.removeAttribute("aria-activedescendant");
    query.value = "";
  };
})();
