"use strict";

(() => {
  function markdownLink(label, destination) {
    const href = destination.trim();
    // Validate the browser's interpretation, then keep local paths relative.
    // An entity in a scheme could otherwise be decoded later by Markdown.
    let url;
    try { url = new URL(href, "https://blog.invalid/"); } catch {}
    if (!href || !url || !["https:", "http:", "mailto:"].includes(url.protocol) ||
        /[\\\u0000-\u001f\u007f]/.test(href) || /^[^/?#:]*&(?:#|\w+;)/i.test(href) ||
        (/^https?:/i.test(href) && !/^https?:\/\/[^/\s]/i.test(href)) ||
        (url.protocol === "mailto:" && !url.pathname))
      throw Error("请填写有效的网页地址、mailto 邮箱链接、相对路径或页内锚点。");
    const title = (label.trim() || href).replace(/\r?\n/g," ").replace(/[\\[\]<>&*_`~|]/g, "\\$&");
    const path = href.replace(/[\s<>"|]/gu, encodeURIComponent).replace(/[()]/g, "\\$&")
      .replace(/&(?=(?:#\d+|#x[\da-f]+|\w+);)/gi, "&amp;");
    return "[" + title + "](" + path + ")";
  }

  if (typeof module !== "undefined") { module.exports = {markdownLink}; return; }

  const dialog = document.createElement("dialog");
  dialog.id = "link-dialog";
  dialog.setAttribute("aria-labelledby","link-heading");
  dialog.innerHTML = `
    <header>
      <h2 id="link-heading">插入链接</h2>
      <div class="modes" role="group" aria-label="链接来源">
        <button id="link-internal">站内文稿</button>
        <button id="link-manual">输入地址</button>
      </div>
    </header>
    <div id="link-library">
      <label>${icon("search")}
        <input id="link-query" type="search" maxlength="250" placeholder="搜索标题、日期，或粘贴网址" autocomplete="off" spellcheck="false"
          aria-label="搜索站内文稿" role="combobox" aria-controls="link-results" aria-autocomplete="list" aria-expanded="true">
      </label>
      <div id="link-results" role="listbox" aria-label="可链接的文章和页面"></div>
      <p id="link-status" role="status"></p>
    </div>
    <label id="link-address">链接地址
      <input id="link-url" inputmode="url" placeholder="https://、mailto:、相对路径或 #锚点" spellcheck="false" autocomplete="off">
    </label>
    <label>显示文字<input id="link-text" autocomplete="off"></label>
    <p class="error" role="alert"></p>
    <footer class="actions">
      <button id="link-cancel">取消</button>
      <button id="link-insert" class="primary">插入链接</button>
    </footer>`;
  document.body.append(dialog);
  const query = $("link-query"), list = $("link-results"), status = $("link-status");
  const url = $("link-url"), label = $("link-text"), choose = $("link-insert");
  const error = dialog.querySelector(".error");
  const isAddress = value => /^(?:https?:\/\/|mailto:|\.{0,2}\/|#)\S+$/i.test(value);
  let context, items, results, selected, manual, composing;

  function update() {
    const item = results[selected];
    label.placeholder = manual ? "留空使用链接地址" : item?.title || "留空使用文稿标题";
    choose.disabled = manual ? !url.value.trim() : !item;
    status.title = status.textContent = item?.href || "";
  }
  function mode(value) {
    manual = value;
    $("link-manual").setAttribute("aria-pressed", value);
    $("link-internal").setAttribute("aria-pressed", !value);
    $("link-library").hidden = value;
    $("link-address").hidden = !value;
    error.textContent = "";
    update();
    (manual ? url : query).focus();
  }
  function select(index) {
    if (!results[index]) return;
    list.children[selected]?.setAttribute("aria-selected","false");
    selected = index;
    const option = list.children[index];
    option.setAttribute("aria-selected","true");
    query.setAttribute("aria-activedescendant",option.id);
    option.scrollIntoView({block:"nearest"});
    update();
  }
  function render() {
    if (!items) return;
    const words = query.value.normalize().toLowerCase().split(/\s+/).filter(Boolean);
    const {highlight} = libraryQuery(query.value);
    results = items.filter(item => words.every(word => item.search.includes(word)));
    list.innerHTML = results.map((item,index) =>
      '<div role="option" aria-selected="false" id="link-item-' + index + '" data-index="' + index +
      '" title="' + escapeHTML(item.title + " · " + item.path) + '">' + icon(item.is_page ? "page" : "files") +
      '<span>' + highlight(item.title) + '</span><small>' + (item.is_page ? "页面" : highlight(item.date)) +
      '</small></div>').join("");
    list.scrollTop = 0;
    query.removeAttribute("aria-activedescendant");
    selected = -1;
    if (!results.length) {
      list.textContent = items.length ? "没有匹配的文稿" : "暂无可链接的其他文章或页面";
      update();
    } else select(0);
  }
  window.openLinkDialog = async () => {
    if (!current || busy || editing || dialog.open) return;
    const selection = box.value.slice(box.selectionStart,box.selectionEnd);
    const text = selection.trim().replace(/\r?\n/g," ");
    const start = text ? box.selectionStart + selection.search(/\S/) : box.selectionStart;
    const end = text ? box.selectionStart + selection.trimEnd().length : box.selectionEnd;
    const request = {root:session.root, path:current.path, start, end};
    context = request;
    items = null;
    results = [];
    selected = -1;
    composing = false;
    query.value = "";
    label.value = text;
    url.value = isAddress(text) ? text : "";
    list.textContent = "正在读取文库…";
    show(dialog.id);
    mode(!!url.value);
    try {
      const data = await articleLinks();
      if (!dialog.open || request !== context) return;
      items = data.filter(item => !item.draft && item.path !== request.path && item.href)
        .map(item => ({...item, search:[item.title,item.date,item.path].join(" ").normalize().toLowerCase()}));
      render();
    } catch (failure) {
      if (dialog.open && request === context) list.textContent = failure.message;
    }
  };
  function confirm() {
    if (choose.disabled || busy || composing || !dialog.open) return;
    const {root,path,start,end} = context;
    if (session?.root !== root || current?.path !== path) { dialog.close(); return; }
    const item = results[selected];
    let markdown;
    try {
      markdown = markdownLink(label.value.trim() || (manual ? "" : item.title), manual ? url.value : item.href);
    } catch (failure) {
      error.textContent = failure.message;
      if (manual) url.focus();
      return;
    }
    dialog.close();
    if (app.dataset.mode === "read") setMode("split");
    insert(markdown, markdown.length, 0, start, end);
  }
  $("link-internal").onclick = () => mode(false);
  $("link-manual").onclick = () => mode(true);
  $("link-cancel").onclick = () => dialog.close();
  choose.onclick = confirm;
  url.oninput = () => { error.textContent = ""; update(); };
  query.oninput = () => { if (!composing) render(); };
  query.onpaste = event => {
    const value = event.clipboardData.getData("text/plain").trim();
    if (!isAddress(value)) return;
    event.preventDefault();
    url.value = value;
    mode(true);
  };
  list.onclick = event => {
    const option = event.target.closest("[data-index]");
    if (!option) return;
    select(Number(option.dataset.index));
    query.focus({preventScroll:true});
    if (event.detail === 2) confirm();
  };
  dialog.addEventListener("compositionstart", () => { composing = true; });
  dialog.addEventListener("compositionend", event => {
    composing = false;
    if (event.target === query) render();
  });
  dialog.onkeydown = event => {
    if (composing || event.isComposing || event.keyCode === 229) return;
    if (event.target === query && ["ArrowDown","ArrowUp"].includes(event.key)) {
      event.preventDefault();
      select(selected + (event.key === "ArrowDown" ? 1 : -1));
    } else if (event.key === "Enter" && event.target.matches("input")) {
      event.preventDefault();
      confirm();
    }
  };
  dialog.oncancel = event => { if (composing) event.preventDefault(); };
  dialog.onclose = () => {
    if (dialog.open) return;
    items = context = results = null;
    list.replaceChildren();
    query.removeAttribute("aria-activedescendant");
    label.value = url.value = query.value = "";
  };
})();
