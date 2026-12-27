"use strict";

(() => {
  const toggle = $("find-doc");
  const bar = document.createElement("div");
  bar.id = "find-bar";
  bar.hidden = true;
  bar.setAttribute("role", "search");
  bar.setAttribute("aria-label", "在正文中查找和替换");
  bar.innerHTML = `
    <div class="find-row">
      <button id="find-expand" title="展开替换" aria-expanded="false" aria-controls="replace-row">${icon("right")}</button>
      <div class="find-field">
        <input id="find-query" placeholder="查找正文" aria-label="查找正文" autocomplete="off" spellcheck="false">
        <span id="find-count" role="status"></span>
        <button id="find-case" title="区分大小写" aria-pressed="false">Aa</button>
      </div>
      <button id="find-prev" title="上一个 (Shift+Enter)">${icon("down")}</button>
      <button id="find-next" title="下一个 (Enter)">${icon("down")}</button>
      <button id="find-close" title="关闭查找 (Esc)">${icon("close")}</button>
    </div>
    <div id="replace-row" class="find-row" hidden>
      <div class="find-field">
        <input id="find-replacement" placeholder="替换为" aria-label="替换为" autocomplete="off" spellcheck="false">
      </div>
      <button id="replace-one">替换</button>
      <button id="replace-all">全部替换</button>
    </div>`;
  $("tools").after(bar);
  toggle.setAttribute("aria-controls", bar.id);
  toggle.setAttribute("aria-pressed", "false");
  for (const button of bar.querySelectorAll("button[title]")) button.setAttribute("aria-label", button.title);
  const query = $("find-query"), replacement = $("find-replacement");
  const count = $("find-count"), expand = $("find-expand");
  const mask = document.createElement("pre");
  mask.id = "find-mask";
  mask.setAttribute("aria-hidden", "true");
  mask.hidden = true;
  $("highlight").before(mask);

  let hits = [], index = 0, anchor = 0, anchorEnd = 0, source = "";
  let replacing = false, undoReplacement = false, composing = false;
  const currentOnly = () => hits.length > 1000;

  // Draw backgrounds under the existing syntax layer so a blurred textarea
  // still shows the selected match. Use its exact font, wrapping and scrollbar width.
  function align(layer) {
    const style = getComputedStyle(box);
    for (const name of ["padding", "fontFamily", "fontSize", "fontWeight",
      "letterSpacing", "fontVariantLigatures", "tabSize", "whiteSpace", "wordBreak", "overflowWrap"]) {
      layer.style[name] = style[name];
    }
    // Keep line-height unitless. A rounded pixel value drifts over long documents.
    layer.style.lineHeight = parseFloat(style.lineHeight) / parseFloat(style.fontSize);
    layer.style.width = box.clientWidth + "px";
    layer.scrollTop = box.scrollTop;
  }
  function reveal(marker, layer) {
    const rect = marker.getBoundingClientRect();
    const top = rect.top - layer.getBoundingClientRect().top;
    if (top < 0 || top + rect.height > box.clientHeight) {
      box.scrollTop = layer.scrollTop + top - box.clientHeight / 3;
    }
    layer.scrollTop = box.scrollTop;
  }
  window.revealDocumentRange = (start, end = start) => {
    box.setSelectionRange(start, end);
    const ruler = mask.cloneNode(false);
    ruler.removeAttribute("id");
    ruler.className = "find-ruler";
    ruler.hidden = false;
    const marker = document.createElement("span");
    marker.textContent = "\u200b";
    ruler.append(box.value.slice(0, start), marker, box.value.slice(start));
    mask.before(ruler);
    align(ruler);
    reveal(marker, ruler);
    ruler.remove();
  };
  box.addEventListener("scroll", () => { if (!mask.hidden) mask.scrollTop = box.scrollTop; });
  new ResizeObserver(() => {
    if (mask.hidden) return;
    align(mask);
    if (bar.contains(document.activeElement)) reveal(mask.querySelector(".active"), mask);
  }).observe(box);

  function markHits() {
    mask.hidden = !hits.length;
    mask.replaceChildren();
    if (mask.hidden) return;
    const fragment = document.createDocumentFragment();
    let offset = 0;
    for (const from of currentOnly() ? [hits[index]] : hits) {
      const mark = document.createElement("mark");
      mark.textContent = source.slice(from, from + query.value.length);
      fragment.append(source.slice(offset, from), mark);
      offset = from + query.value.length;
    }
    fragment.append(source.slice(offset) + (source.endsWith("\n") ? "\u200b" : ""));
    mask.append(fragment);
    align(mask);
  }
  function selectHit(select = true) {
    const total = hits.length;
    count.textContent = total ? (index + 1) + " / " + total : query.value ? "无结果" : "";
    for (const id of ["find-prev","find-next","replace-one","replace-all"]) $(id).disabled = !total;
    if (!total) {
      if (select) box.setSelectionRange(anchor, anchorEnd);
      return;
    }
    mask.querySelector(".active")?.classList.remove("active");
    const marker = mask.children[currentOnly() ? 0 : index];
    marker.classList.add("active");
    if (select) {
      const start = hits[index];
      box.setSelectionRange(start, start + query.value.length);
      reveal(marker, mask);
    }
  }
  function pattern() {
    const literal = query.value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    return new RegExp(literal, pressed("find-case") ? "gu" : "giu");
  }
  function search(select = true) {
    source = box.value;
    let tooLong = false;
    try {
      hits = query.value ? Array.from(source.matchAll(pattern()), match => match.index) : [];
    } catch (error) {
      if (!(error instanceof SyntaxError)) throw error;
      hits = [];
      tooLong = true;
    }
    index = Math.max(0, hits.findIndex(start => start >= anchor));
    markHits();
    selectHit(select);
    if (tooLong) count.textContent = "请缩短关键词";
  }
  function jump(step) {
    if (!hits.length || composing) return;
    index = (index + step + hits.length) % hits.length;
    if (currentOnly()) markHits();
    selectHit();
  }
  function replace(all) {
    if (!hits.length || composing || editing || busy) return;
    if (source !== box.value) return search();
    const start = hits[index];
    const text = replacement.value;
    const focus = document.activeElement === replacement ? replacement : query;
    const total = hits.length;
    // One native insertion per operation, even for "replace all". A callback
    // keeps replacement text such as $& literal.
    replacing = true;
    try {
      if (all) insert(source.replace(pattern(), () => text), hits[0] + text.length, 0, 0, source.length);
      else insert(text, text.length, 0, start, start + query.value.length);
    } finally {
      replacing = false;
    }
    undoReplacement = source !== box.value;
    anchor = anchorEnd = box.selectionEnd;
    search(!all);
    focus.focus({preventScroll:true});
    if (all) toast("已替换 " + total + " 处");
  }
  function expandReplace(open) {
    $("replace-row").hidden = !open;
    expand.setAttribute("aria-expanded", String(open));
    expand.title = open ? "收起替换" : "展开替换";
    expand.setAttribute("aria-label", expand.title);
  }
  function open(text) {
    if (!current || app.hidden) return;
    if (app.dataset.mode === "read") setMode("edit");
    if (isNarrow.matches) app.classList.add("collapsed");
    const selected = box.value.slice(box.selectionStart, box.selectionEnd);
    anchor = box.selectionStart;
    anchorEnd = box.selectionEnd;
    if (typeof text === "string") {
      query.value = text;
      anchor = anchorEnd = 0;
      $("find-case").setAttribute("aria-pressed", "false");
    } else if (selected && !selected.includes("\n") && (bar.hidden || document.activeElement === box)) {
      query.value = selected;
    }
    bar.hidden = false;
    toggle.setAttribute("aria-pressed", "true");
    search();
    const focus = () => { if (!bar.hidden) { query.focus(); query.select(); } };
    if (app.inert) requestAnimationFrame(focus);
    else focus();
  }
  function close() {
    bar.hidden = mask.hidden = true;
    toggle.setAttribute("aria-pressed", "false");
    expandReplace(false);
    mask.replaceChildren();
    hits = [];
    query.value = replacement.value = source = "";
    composing = undoReplacement = false;
  }
  function dismiss() { close(); box.focus({preventScroll:true}); }
  window.openDocumentFind = open;
  window.closeDocumentFind = close;
  shortcuts.push(["查找与替换", "⌘F", open]);
  toggle.onclick = () => bar.hidden ? open() : dismiss();
  $("find-close").onclick = dismiss;
  $("find-prev").onclick = () => jump(-1);
  $("find-next").onclick = () => jump(1);
  $("find-case").onclick = () => {
    $("find-case").setAttribute("aria-pressed", !pressed("find-case"));
    search();
  };
  expand.onclick = () => {
    expandReplace($("replace-row").hidden);
    ($("replace-row").hidden ? query : replacement).focus();
  };
  $("replace-one").onclick = () => replace(false);
  $("replace-all").onclick = () => replace(true);
  bar.onmousedown = event => {
    if (!event.target.closest("button")) return;
    event.preventDefault();
    if (!bar.contains(document.activeElement)) query.focus();
  };
  bar.addEventListener("compositionstart", () => { composing = true; });
  bar.addEventListener("compositionend", event => {
    composing = false;
    if (event.target === query) search();
  });
  bar.oninput = event => {
    undoReplacement = false;
    if (event.target === query && !event.isComposing && !composing) search();
  };
  function edited() {
    if (bar.hidden || replacing || editing) return;
    anchor = box.selectionStart;
    anchorEnd = box.selectionEnd;
    undoReplacement = false;
    search(false);
  }
  box.addEventListener("input", edited);
  box.addEventListener("compositionstart", () => { mask.hidden = true; });
  box.addEventListener("compositionend", edited);
  document.addEventListener("keydown", event => {
    if (bar.hidden || busy || editing || composing || event.isComposing || event.keyCode === 229 ||
        document.querySelector("dialog[open]") || !event.target.closest(".editor")) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      dismiss();
    } else if (event.key === "Enter" && (event.target === query || event.target === replacement)) {
      event.preventDefault();
      if (event.target === replacement && !event.shiftKey) replace(false);
      else jump(event.shiftKey ? -1 : 1);
    } else if (undoReplacement && bar.contains(event.target) && (event.metaKey || event.ctrlKey) &&
               event.key.toLowerCase() === "z" && !event.shiftKey && !event.altKey) {
      event.preventDefault();
      box.focus();
      document.execCommand("undo");
    }
  }, true);
})();
