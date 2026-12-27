"use strict";

(() => {
  const fold = text => text.toLowerCase().normalize();
  const captionOf = file => file.name.replace(/\.[^.]+$/, "");
  function markdownFor(file) {
    if (file.caption === undefined) return file.markdown;
    const alt = file.caption.trim().replace(/[\r\n]+/g," ").replace(/[\\[\]<>!*_`&~|]/g, "\\$&");
    return "\n![" + alt + "](<" + file.cover + ">)\n";
  }
  function filterFiles(files, {kind, usage, query, sort, path}) {
    const terms = fold(query).trim().split(/\s+/);
    const matches = files.filter(file => {
      if (kind !== "all" && file.kind !== kind) return false;
      const refs = file.refs || [];
      if (usage === "current" && !refs.some(ref => ref.path === path)) return false;
      if (usage === "used" && !refs.length) return false;
      if (usage === "unused" && refs.length) return false;
      if (usage === "drafts" && !(refs.length && refs.every(ref => ref.draft))) return false;
      return terms.every(term => file.search.includes(term));
    });
    if (sort === "size") matches.sort((a,b) => b.bytes - a.bytes);
    if (sort === "name") {
      const names = new Intl.Collator("zh-CN", {numeric:true});
      matches.sort((a,b) => names.compare(a.name,b.name));
    }
    return matches;
  }
  if (typeof module !== "undefined") { module.exports = {filterFiles, markdownFor}; return; }

  const dialog = document.createElement("dialog");
  dialog.id = "assets";
  dialog.setAttribute("aria-labelledby", "assets-title");
  dialog.innerHTML = `
    <header>
      <h2 id="assets-title">媒体库</h2>
      <div id="asset-kinds" role="group" aria-label="素材类型">
        <button data-kind="all">全部</button>
        <button data-kind="image">图片</button>
        <button data-kind="video">视频</button>
      </div>
      <label>${icon("search")}<input type="search" id="asset-query" aria-label="搜索文件、目录或引用文稿"
        placeholder="搜索文件、目录或引用文稿" autocomplete="off" spellcheck="false" aria-controls="asset-grid" autofocus></label>
      <button id="asset-close" class="icon-btn" title="关闭 (Esc)" aria-label="关闭媒体库">${icon("close")}</button>
    </header>
    <div id="asset-browser">
      <section id="asset-files" aria-label="媒体文件">
        <div id="asset-filters">
          <select id="asset-usage" aria-label="使用范围" disabled>
            <option value="all">全部用途</option>
            <option value="current">当前文稿</option>
            <option value="used">已引用</option>
            <option value="drafts">仅草稿引用</option>
            <option value="unused">未发现引用</option>
          </select>
          <select id="asset-sort" aria-label="文件排序">
            <option value="recent">最近修改</option>
            <option value="size">从大到小</option>
            <option value="name">文件名</option>
          </select>
          <div class="grow"></div>
          <button id="asset-multi" aria-pressed="false" title="按点选顺序插入多个文件">${icon("checklist")}多选</button>
        </div>
        <div id="asset-grid" role="listbox" aria-label="媒体文件"></div>
        <div id="asset-empty">
          ${icon("folder")}<p role="status"></p>
          <button id="asset-retry" class="btn" hidden>重新加载</button>
        </div>
      </section>
      <aside aria-label="所选文件">
        <div id="asset-preview"></div>
        <div id="asset-detail">
          <strong id="asset-name"></strong>
          <span id="asset-info"></span>
          <span id="asset-path"></span>
          <label id="asset-caption-row">插入说明
            <input id="asset-caption" placeholder="留空不显示说明" autocomplete="off">
          </label>
          <section id="asset-refs" aria-label="使用位置">
            <strong id="asset-ref-title"></strong><div id="asset-ref-list"></div>
          </section>
        </div>
      </aside>
    </div>
    <footer>
      <span id="asset-count" role="status"></span>
      <button id="asset-only" aria-pressed="false" hidden>只看已选</button>
      <button id="asset-clear" hidden>清空</button>
      <div class="grow"></div>
      <button id="asset-cancel" class="btn">取消</button>
      <button id="asset-choose" class="btn primary" disabled>插入正文</button>
    </footer>`;
  document.body.append(dialog);
  const grid = $("asset-grid"), viewer = $("asset-preview"), empty = $("asset-empty");
  const details = dialog.querySelector("aside");
  const query = $("asset-query"), kinds = $("asset-kinds"), choose = $("asset-choose");
  const scope = $("asset-usage"), sort = $("asset-sort"), multi = $("asset-multi");
  const only = $("asset-only"), clear = $("asset-clear"), caption = $("asset-caption");
  const queue = new Set();
  const multiple = () => multi.getAttribute("aria-pressed") === "true";
  const queuedOnly = () => only.getAttribute("aria-pressed") === "true";
  let context, files, results = [], selected = -1, kind, composing = false;

  // Only decode originals near the viewport. Video metadata is requested
  // for the selected video alone, never for all thumbnails in the grid.
  const observer = new IntersectionObserver(entries => {
    for (const {target, isIntersecting} of entries) {
      if (!grid.contains(target)) continue;
      if (isIntersecting) target.src = target.dataset.src;
      else target.removeAttribute("src");
    }
  }, {root:grid, rootMargin:"200px 0px"});

  function clearPreview() {
    const video = viewer.querySelector("video");
    if (video) {
      video.pause();
      video.removeAttribute("src");
      video.load();
    }
    viewer.replaceChildren();
  }
  function size(bytes) {
    const unit = Math.min(3, Math.floor(Math.log(Math.max(bytes, 1)) / Math.log(1024)));
    const value = bytes / 1024 ** unit;
    return Number(value.toFixed(unit ? 1 : 0)) + " " + ["B", "KB", "MB", "GB"][unit];
  }
  function locate(item, ref) {
    dialog.close();
    run(async () => {
      if (ref.path !== current.path) {
        if (documents().some(doc => doc.path === ref.path)) await openDoc(ref.path);
        else await boot(ref.path);
      }
      if (current?.path !== ref.path) throw Error("文稿已移动，请重新打开媒体库");
      if (ref.body) {
        const term = [item.cover.slice(1), item.path, item.cover.split("/").pop(), item.name]
          .find(part => box.value.includes(part));
        if (term) return window.openDocumentFind(term);
      }
      if (ref.cover) requestAnimationFrame(() => { $("properties").click(); $("cover").select(); });
    });
  }
  function references(item) {
    if (!item) return;
    const list = $("asset-ref-list"), title = $("asset-ref-title");
    list.replaceChildren();
    if (!item.refs) {
      title.textContent = context.error ? "无法读取使用位置" : "正在检查使用位置…";
      if (context.error) {
        const retry = document.createElement("button");
        retry.title = context.error;
        retry.textContent = "重新检查";
        retry.onclick = () => loadUsage(context);
        list.append(retry);
      }
      return;
    }
    title.textContent = item.refs.length ? "使用位置 · " + item.refs.length : "未发现引用";
    if (!item.refs.length) {
      list.textContent = "已检查正文、封面和站点头像。主题样式与脚本可能仍在使用此文件。";
      return;
    }
    for (const ref of item.refs) {
      const canOpen = !context.cover && !multiple() && !ref.avatar;
      const row = document.createElement(canOpen ? "button" : "div");
      const label = [ref.draft && "草稿", ref.is_page && "页面", ref.body && "正文", ref.cover && "封面"].filter(Boolean).join(" · ");
      row.title = [ref.title, ref.path].filter(Boolean).join(" · ");
      row.innerHTML = "<span>" + escapeHTML(ref.title) + "</span><small>" + label + "</small>" + (canOpen ? icon("right") : "");
      if (canOpen) row.onclick = () => locate(item, ref);
      list.append(row);
    }
  }
  function enlarge() {
    const images = results.filter(item => item.kind === "image");
    const request = context;
    window.viewImages(images.map(item => ({url:item.url, label:item.name})), images.indexOf(results[selected]), {
      label:"选中此图",
      run(index) {
        if (request !== context || !dialog.open) return;
        const item = images[index];
        select(results.indexOf(item), true);
        if (multiple() && !queue.has(item)) toggleFile(item);
      }
    });
  }
  function inspect(item) {
    clearPreview();
    caption.value = item.caption ?? captionOf(item);
    references(item);
    const video = item.kind === "video";
    const media = document.createElement(video ? "video" : "img");
    const info = $("asset-info");
    $("asset-name").textContent = item.name;
    $("asset-name").title = item.name;
    $("asset-path").title = $("asset-path").textContent = item.path;
    const details = (video ? "视频" : "图片") + " · " + size(item.bytes);
    info.textContent = details;
    if (video) {
      media.controls = media.playsInline = true;
      media.preload = "metadata";
      media.setAttribute("aria-label", item.name);
    } else {
      media.alt = item.name;
      media.title = "放大查看";
      media.tabIndex = 0;
      media.setAttribute("role", "button");
      media.setAttribute("aria-label", "放大查看 " + item.name);
      media.onclick = enlarge;
      media.onkeydown = event => {
        if (event.key === "Enter" || event.key === " ") { event.preventDefault(); enlarge(); }
      };
    }
    media.onload = media.onloadedmetadata = () => {
      if (!viewer.contains(media)) return;
      const w = media.videoWidth || media.naturalWidth;
      const h = media.videoHeight || media.naturalHeight;
      if (w && h) info.textContent = details + " · " + w + " × " + h;
    };
    media.onerror = () => {
      if (viewer.contains(media)) viewer.textContent = "此文件无法预览";
    };
    media.src = item.url;
    viewer.append(media);
  }
  function select(index, focus = false) {
    if (!results[index]) return;
    const option = grid.children[index];
    if (index !== selected) {
      const old = grid.children[selected];
      if (old) old.tabIndex = -1;
      selected = index;
      option.tabIndex = 0;
      inspect(results[index]);
      updateSelection();
    }
    if (focus) option.focus({preventScroll:true});
    option.scrollIntoView({block:"nearest"});
  }
  function updateSelection() {
    const many = multiple();
    const order = new Map([...queue].map((file, i) => [file, i + 1]));
    results.forEach((item, i) => {
      const option = grid.children[i];
      const on = many ? queue.has(item) : i === selected;
      option.setAttribute("aria-selected", on);
      if (many) option.dataset.order = order.get(item) || "";
      else delete option.dataset.order;
    });
    const total = results.reduce((sum, file) => sum + file.bytes, 0);
    $("asset-count").textContent = results.length + " 个文件" + (total ? " · " + size(total) : "");
    only.hidden = clear.hidden = !many;
    only.disabled = clear.disabled = !queue.size;
    choose.disabled = many ? !queue.size : selected < 0;
    choose.textContent = context.cover ? "使用这张图片" : many ? "插入 " + queue.size + " 个文件" : "插入正文";
  }
  function setMulti(value) {
    multi.setAttribute("aria-pressed", value);
    grid.setAttribute("aria-multiselectable", value);
    if (!value) {
      queue.clear();
      only.setAttribute("aria-pressed", false);
    }
    render();
    references(results[selected]);
    updateSelection();
  }
  function toggleFile(item) {
    if (!queue.delete(item)) queue.add(item);
    if (queuedOnly()) {
      const focused = grid.contains(document.activeElement), index = selected;
      if (!queue.size) only.setAttribute("aria-pressed", false);
      render();
      if (focused) {
        if (results.length) select(Math.min(index, results.length - 1), true);
        else query.focus();
      }
    }
    updateSelection();
  }
  function reset() {
    observer.disconnect();
    clearPreview();
    grid.replaceChildren();
    selected = -1;
    results = [];
    choose.disabled = true;
  }
  function message(text, retry = false) {
    details.hidden = grid.hidden = true;
    empty.hidden = false;
    empty.querySelector("p").textContent = text;
    $("asset-retry").hidden = !retry;
  }
  function render(prefer, first = false) {
    if (!files) return;
    const previous = results[selected];
    const queued = queuedOnly();
    for (const field of [query, sort, ...kinds.children]) field.disabled = queued;
    scope.disabled = queued || !context.indexed;
    const matches = queued ? [...queue] : filterFiles(files, {
      kind, usage:scope.value, query:query.value, sort:sort.value, path:context.path
    });
    if (matches.length && matches.length === results.length && matches.every((file, i) => file === results[i])) {
      if (first) select(0);
      return;
    }
    reset();
    results = matches;
    if (!results.length) {
      updateSelection();
      if (query.value.trim() && !context.indexed && !context.error && files.length) message("正在搜索引用文稿…");
      else if (query.value.trim() || scope.value !== "all") message("没有匹配的文件");
      else if (kind === "video") message("还没有视频");
      else message(kind === "image" ? "还没有图片" : "媒体库为空，插入的本地图片和视频会显示在这里。");
      return;
    }
    empty.hidden = true;
    details.hidden = grid.hidden = false;
    const fragment = document.createDocumentFragment();
    results.forEach((item, index) => {
      const option = document.createElement("button");
      option.dataset.index = index;
      option.tabIndex = -1;
      option.title = item.path;
      option.setAttribute("role", "option");
      option.setAttribute("aria-selected", "false");
      const thumb = document.createElement("span");
      if (item.kind === "image") {
        const image = new Image();
        image.alt = "";
        image.decoding = "async";
        image.loading = "lazy";
        image.dataset.src = item.url;
        image.onerror = () => { if (image.hasAttribute("src")) thumb.innerHTML = icon("image"); };
        thumb.append(image);
        observer.observe(image);
      } else {
        thumb.innerHTML = icon("video");
        thumb.append(item.name.split(".").pop().toUpperCase());
      }
      const name = document.createElement("small");
      name.textContent = item.name;
      option.append(thumb, name);
      fragment.append(option);
    });
    grid.append(fragment);
    grid.scrollTop = 0;
    const preferred = prefer?.replace(/^(?:\.\.?\/|\/)+/, "");
    const index = results.findIndex(item => item === previous ||
      (preferred && (item.path === preferred || item.cover === "/" + preferred)));
    select(first ? 0 : Math.max(0, index));
  }
  function filter(value) {
    kind = value;
    for (const button of kinds.children) button.setAttribute("aria-pressed", button.dataset.kind === kind);
    render();
  }

  async function loadUsage(request) {
    request.error = "";
    references(results[selected]);
    try {
      const {uses} = await api("assets/usage", {
        path:request.path, title:$("title").value, draft:$("draft").checked,
        body:box.value, cover:request.cover ? $("cover").value : current.cover
      });
      if (request !== context || !dialog.open) return;
      for (const file of files) {
        file.refs = uses[file.path] || [];
        file.refs.sort((a,b) => Number(b.path === request.path) - Number(a.path === request.path));
        file.search = fold([file.path, ...file.refs.map(ref => ref.title)].join(" "));
      }
      request.indexed = true;
      render();
    } catch (error) {
      if (request !== context || !dialog.open) return;
      request.error = error.message;
      if (!results.length) message("无法检查引用文稿，请重试或按文件名搜索", true);
    }
    references(results[selected]);
  }
  async function load() {
    const request = context;
    message("正在读取媒体库…");
    try {
      const {items} = await api("assets");
      if (request !== context || !dialog.open) return;
      files = items.map(item => ({...item, search:fold(item.path)}));
      render(request.cover ? $("cover").value : null);
      if (items.length) loadUsage(request);
    } catch (error) {
      if (request === context && dialog.open) message(error.message, true);
    }
  }
  function open(cover) {
    if (!current || busy || editing || dialog.open) return;
    reset();
    composing = false;
    context = {cover, root:session.root, path:current.path, start:box.selectionStart, end:box.selectionEnd};
    files = null;
    query.value = $("asset-count").textContent = "";
    scope.value = "all";
    sort.value = "recent";
    scope.disabled = true;
    query.disabled = sort.disabled = false;
    for (const button of kinds.children) button.disabled = false;
    kinds.hidden = multi.hidden = $("asset-caption-row").hidden = cover;
    setMulti(false);
    $("assets-title").textContent = cover ? "选择封面" : "媒体库";
    filter(cover ? "image" : "all");
    show("assets");
    load();
  }
  function confirm() {
    if (choose.disabled || !dialog.open || composing || busy) return;
    const items = multiple() ? [...queue] : [results[selected]];
    const {cover, root, path, start, end} = context;
    dialog.close();
    if (session?.root !== root || current?.path !== path) return;
    if (cover) {
      $("cover").value = items[0].cover;
      $("cover").focus();
    } else {
      if (app.dataset.mode === "read") setMode("split");
      insert(items.map(markdownFor).join(""), undefined, 0, start, end);
    }
  }

  $("open-assets").onclick = () => open(false);
  $("pick-cover").onclick = event => { event.preventDefault(); open(true); };
  $("asset-retry").onclick = () => {
    if (!files) return load();
    message("正在搜索引用文稿…");
    loadUsage(context);
  };
  $("asset-close").onclick = $("asset-cancel").onclick = () => dialog.close();
  dialog.oncancel = event => { if (composing) event.preventDefault(); };
  dialog.onkeydown = event => {
    if (composing || event.isComposing || event.keyCode === 229) return;
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
      event.preventDefault();
      if (queuedOnly()) only.click();
      query.focus();
      query.select();
    }
    if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
      event.preventDefault();
      confirm();
    }
  };
  dialog.onclose = () => {
    if (dialog.open) return;
    reset();
    queue.clear();
    files = context = null;
    composing = false;
    $("asset-name").textContent = $("asset-info").textContent = $("asset-path").textContent = "";
    $("asset-path").title = query.value = caption.value = "";
    $("asset-ref-list").replaceChildren();
  };
  choose.onclick = confirm;
  caption.oninput = () => { results[selected].caption = caption.value; };
  scope.onchange = sort.onchange = () => render(null, true);
  multi.onclick = () => setMulti(!multiple());
  only.onclick = () => {
    only.setAttribute("aria-pressed", !queuedOnly());
    render();
  };
  clear.onclick = () => {
    queue.clear();
    only.setAttribute("aria-pressed", false);
    render();
    updateSelection();
  };
  kinds.onclick = event => { if (event.target.dataset.kind) filter(event.target.dataset.kind); };
  dialog.addEventListener("compositionstart", () => { composing = true; });
  dialog.addEventListener("compositionend", event => { composing = false; if (event.target === query) render(); });
  query.oninput = event => { if (!composing && !event.isComposing) render(); };
  query.onkeydown = event => {
    if (composing || event.isComposing || event.keyCode === 229 || event.metaKey || event.ctrlKey) return;
    if (event.key === "Escape" && query.value) {
      event.preventDefault();
      query.value = "";
      render();
      return;
    }
    if (!results.length) return;
    if (event.key === "ArrowDown" || event.key === "Enter") {
      event.preventDefault();
      select(selected, true);
    }
  };
  grid.onclick = event => {
    const option = event.target.closest("[data-index]");
    if (!option || event.detail > 1) return;
    const index = Number(option.dataset.index);
    if (!context.cover && !multiple() && (event.metaKey || event.ctrlKey || event.shiftKey)) {
      setMulti(true);
      if (index !== selected) queue.add(results[selected]);
    }
    const from = selected;
    select(index, true);
    if (!multiple()) return;
    if (event.shiftKey) {
      const next = Math.sign(index - from) || 1;
      for (let i = from; i !== index; i += next) queue.add(results[i]);
      queue.add(results[index]);
      updateSelection();
    } else toggleFile(results[index]);
  };
  grid.ondblclick = event => { if (!multiple() && event.target.closest("[data-index]")) confirm(); };
  grid.onkeydown = event => {
    if (event.isComposing || event.keyCode === 229) return;
    if (multiple() && (event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "a") {
      event.preventDefault();
      for (const item of results) queue.add(item);
      updateSelection();
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      confirm();
      return;
    }
    const columns = getComputedStyle(grid).gridTemplateColumns.split(" ").length;
    const next = {ArrowLeft:selected - 1, ArrowRight:selected + 1, ArrowUp:selected - columns,
      ArrowDown:selected + columns, Home:0, End:results.length - 1}[event.key];
    if (typeof next === "number") {
      event.preventDefault();
      select(Math.max(0, Math.min(results.length - 1, next)), true);
    }
  };
})();
