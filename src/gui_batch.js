"use strict";

(() => {
  const dialog = $("batch"), list = $("batch-list"), searchField = $("batch-search");
  const selectAll = $("batch-all"), only = $("batch-selected"), clear = $("batch-clear");
  const mode = $("batch-category-mode"), category = $("batch-category"), add = $("batch-add");
  const remove = $("batch-remove"), apply = $("batch-apply"), reload = $("batch-reload");
  const error = dialog.querySelector(".error");
  const selected = new Set(), excluded = new Set();
  let rows = [], visible = [];
  const changes = () => ({
    category:mode.value === "keep" ? undefined : mode.value === "clear" ? "" : category.value.trim(),
    add_tags:parseTags(add.value), remove_tags:[...excluded]
  });
  const terms = (name, tags) => [name || "未分类", ...tags.map(tag => "#" + tag)].join("　");

  function previewChanges() {
    const {category:name, add_tags:tags} = changes();
    const duplicate = tags.find(tag => excluded.has(tag));
    const missing = mode.value === "set" && !name;
    if (reload.hidden) error.textContent = duplicate ? "不能同时添加和移除「" + duplicate + "」" : "";
    let changed = 0;
    for (const {doc, meta} of rows) {
      const chosen = selected.has(doc);
      const next = chosen && (excluded.size || tags.length)
        ? [...new Set([...doc.tags, ...tags].filter(tag => !excluded.has(tag)))] : doc.tags;
      const nextName = chosen && !missing ? name ?? doc.category : doc.category;
      const edited = nextName !== doc.category || next.length !== doc.tags.length ||
        next.some((tag, i) => tag !== doc.tags[i]);
      if (edited) changed++;
      const label = (edited ? "将改为　" : "") + terms(nextName, next);
      if (meta.textContent !== label) meta.textContent = label;
      meta.classList.toggle("changed", edited);
      meta.title = edited ? "原来　" + terms(doc.category, doc.tags) + "\n" + label : label;
    }
    const hidden = selected.size - visible.filter(row => selected.has(row.doc)).length;
    $("batch-count").textContent = "已选 " + selected.size + " 篇" +
      (hidden ? "（含已隐藏的 " + hidden + " 篇）" : "") +
      (selected.size && !changed && !missing && !duplicate ? " · 暂无变化" : "");
    apply.textContent = changed ? "修改 " + changed + " 篇" : "应用修改";
    apply.disabled = !changed || !!duplicate || missing || !reload.hidden;
  }

  function removalChoices() {
    const tags = new Set([...selected].flatMap(doc => doc.tags));
    for (const tag of excluded) if (!tags.has(tag)) excluded.delete(tag);
    remove.replaceChildren();
    if (!tags.size) {
      const hint = document.createElement("small");
      hint.textContent = selected.size ? "所选文章还没有标签" : "选中文章后可在这里移除已有标签";
      remove.append(hint);
    }
    for (const tag of tags) {
      const button = document.createElement("button");
      button.innerHTML = "<span>" + escapeHTML(tag) + "</span>" + icon("close");
      button.title = "移除「" + tag + "」";
      button.setAttribute("aria-pressed", excluded.has(tag));
      button.onclick = () => {
        if (!excluded.delete(tag)) excluded.add(tag);
        button.setAttribute("aria-pressed", excluded.has(tag));
        previewChanges();
      };
      remove.append(button);
    }
  }

  function refresh(selectionChanged = false) {
    const {matches} = libraryQuery(searchField.value);
    const selectedOnly = pressed("batch-selected");
    visible = [];
    let checked = 0;
    for (const row of rows) {
      row.input.checked = selected.has(row.doc);
      row.el.hidden = (selectedOnly && !row.input.checked) || !matches(row.doc);
      if (!row.el.hidden) {
        visible.push(row);
        if (row.input.checked) checked++;
      }
    }
    list.lastElementChild.hidden = visible.length > 0;
    $("batch-total").textContent = "全选当前 " + visible.length + " 篇";
    selectAll.disabled = !visible.length;
    selectAll.checked = !!visible.length && checked === visible.length;
    selectAll.indeterminate = checked > 0 && checked < visible.length;
    clear.disabled = !selected.size;
    only.disabled = !selected.size && !selectedOnly;
    if (selectionChanged) removalChoices();
    previewChanges();
  }

  function makeRow(doc) {
    const el = document.createElement("label");
    el.innerHTML = '<input type="checkbox"><strong>' + (doc.draft ? "<em>草稿</em>" : "") +
      escapeHTML(doc.title) + "</strong><time>" + escapeHTML(doc.date) + "</time><small></small>";
    el.title = doc.title + " · " + doc.path;
    const input = el.querySelector("input");
    input.onchange = () => {
      if (input.checked) selected.add(doc);
      else selected.delete(doc);
      refresh(true);
    };
    return {doc, el, input, meta:el.querySelector("small")};
  }
  $("open-batch").onclick = () => run(() => {
    const visiblePosts = visibleItems.filter(item => !session.pages.includes(item));
    if (visiblePosts.some(item => item.path === current?.path && item.revision !== current.revision))
      return toast("当前文稿已在其他地方更新，请先载入新版或另存为草稿");
    if (!visiblePosts.length) return toast("当前列表中没有可整理的文章");
    selected.clear();
    excluded.clear();
    rows = visiblePosts.map(makeRow);
    const empty = document.createElement("p");
    empty.textContent = "没有匹配的文章";
    list.replaceChildren(...rows.map(row => row.el), empty);
    searchField.value = category.value = add.value = "";
    only.setAttribute("aria-pressed", false);
    mode.value = "keep";
    category.hidden = reload.hidden = true;
    categoryOptions();
    refresh(true);
    show("batch");
    list.scrollTop = remove.scrollTop = remove.closest("section").scrollTop = 0;
  });
  dialog.onclose = () => {
    if (dialog.open) return;
    selected.clear();
    rows = visible = [];
    list.replaceChildren();
    remove.replaceChildren();
  };
  searchField.oninput = () => { refresh(); list.scrollTop = 0; };
  only.onclick = () => {
    only.setAttribute("aria-pressed", !pressed("batch-selected"));
    searchField.value = "";
    refresh();
    list.scrollTop = 0;
  };
  selectAll.onchange = () => {
    for (const {doc} of visible) {
      if (selectAll.checked) selected.add(doc);
      else selected.delete(doc);
    }
    refresh(true);
  };
  clear.onclick = () => {
    selected.clear();
    only.setAttribute("aria-pressed", false);
    refresh(true);
  };
  mode.onchange = () => {
    category.hidden = mode.value !== "set";
    if (!category.hidden) category.focus();
    previewChanges();
  };
  add.oninput = category.oninput = previewChanges;
  reload.onclick = () => run(async () => {
    await boot(current?.path);
    dialog.close();
    toast("文库已重新载入，请核对后重新选择文章");
  });

  const reference = ({path, revision}) => ({path, revision});
  function updateLibrary(updates) {
    // Keep the textarea, caret and native undo history intact. Replacing
    // library entries also invalidates only their cached search text.
    const byPath = new Map(updates.map(update => [update.path, update]));
    session.posts = session.posts.map(doc => byPath.has(doc.path) ? {...doc, ...byPath.get(doc.path)} : doc);
    if (byPath.has(current?.path)) {
      Object.assign(current, byPath.get(current.path));
      renderMeta();
      updateFrame(false);
    }
    filterChoices();
    renderLibrary();
  }
  function undo(items) {
    run(async () => {
      try {
        const {updates, changed} = await api("batch/undo", items);
        updateLibrary(updates);
        toast("已撤销对 " + changed + " 篇文章的整理");
      } catch (failure) {
        if (!failure.conflict) throw failure;
        ask({title:"整理后文稿有更新", text:"为保留后续修改，本次未撤销。重新载入后，可以在各篇文章的版本历史中查看原稿。", ok:"重新载入文库"},
          () => run(() => boot(current?.path)));
      }
    });
  }
  apply.onclick = () => run(async () => {
    if (apply.disabled || !selected.size) return;
    try {
      apply.textContent = "正在整理…";
      const {updates, changed} = await api("batch", {items:[...selected].map(reference), ...changes()});
      dialog.close();
      updateLibrary(updates);
      if (changed) toast("已整理 " + changed + " 篇文章，原稿已备份", () => undo(updates.map(reference)));
      else toast("所选文章没有变化");
    } catch (failure) {
      reload.hidden = false;
      apply.disabled = true;
      apply.textContent = "应用修改";
      error.textContent = failure.message;
      error.scrollIntoView({block:"nearest"});
    }
  });
})();
