"use strict";

// A library refresh can replace list entries, never the open document. Only
// a user-initiated reload or a successful switch writes to the textarea.
function showExternalChange(missing = false, revision = "") {
  const banner = $("external");
  banner.dataset.revision = revision;
  banner.hidden = false;
  $("external-message").textContent = missing ? "原文件已移动或删除，窗口内容仍保留" :
    saveConflict ? "保存冲突，已暂停自动保存" : "这篇文稿在其他地方有了新版";
  $("external-compare").hidden = $("external-reload").hidden = missing;
  if (!dirty) setSaveState(missing ? "已移除" : "有新版", "dirty");
}

function offerDraftCopy() {
  const missing = $("external-compare").hidden;
  ask({
    title:dirty ? "文稿有其他修改" : "另存为草稿",
    text:"把当前窗口的内容保存到新文件，保留磁盘上的版本。",
    label:"副本标题", value:windowDraft().title + "（副本）", ok:"另存为草稿"
  }, title => run(async () => {
    clearTimeout(saveTimer);
    const result = await api("copy", {...windowDraft(), title});
    // The original file may be unreadable. Open the new file directly
    // without requiring the entire library to parse successfully.
    await openDoc(result.path);
    toast("副本已保存，原文件没有改动");
  }, false));
  $("modal-compare").hidden = missing;
}

(() => {
  const refresh = $("refresh-library"), banner = $("external"), compare = $("compare-file");
  let checking = false, lastError = "", focusTimer;
  async function check(manual = false) {
    if (checking || !session?.root || busy || saving || editing || document.querySelector("dialog[open]")) return;
    if (!manual && (document.hidden || !document.hasFocus() || (dirty && !saveConflict))) return;
    checking = true;
    if (manual) refresh.disabled = true;
    const library = session, doc = current, id = changeId, version = current?.revision;
    const posts = session.posts, pages = session.pages, pending = shelfWrites;
    const stale = () => busy || saving || editing || library !== session || doc !== current ||
      current?.revision !== version || id !== changeId || session.posts !== posts || session.pages !== pages ||
      document.querySelector("dialog[open]");
    try {
      await pending;
      const result = await api("changes");
      if (stale() || result.root !== library.root) return;
      if (pending === shelfWrites) applyShelf(result.shelf);
      const revisions = result.revisions;
      const external = doc && revisions[doc.path] !== version;
      if (external) {
        const newlyPaused = dirty && !saveConflict;
        if (newlyPaused) {
          saveConflict = true;
          clearTimeout(saveTimer);
          setSaveState("有冲突", "error");
        }
        if (newlyPaused || banner.hidden || banner.dataset.revision !== (revisions[doc.path] || ""))
          showExternalChange(!revisions[doc.path], revisions[doc.path]);
      } else if (!banner.hidden) {
        banner.hidden = true;
        if (saveConflict && dirty) {
          saveConflict = false;
          markDirty();
        } else if (!dirty) setSaveState("已保存");
      }
      const next = await refreshedLibrary(library, revisions,
        path => api("doc?path=" + encodeURIComponent(path)), () => api("session"));
      if (stale()) return;
      if (next) {
        if (next.root !== library.root) return;
        session.posts = next.posts;
        session.pages = next.pages;
        const available = documents();
        if (doc && !revisions[doc.path]) available.push(doc);
        trail.prune(available);
        updateTravel();
        filterChoices();
        renderLibrary();
      }
      if (manual && !external) toast(next ? "文库已刷新" : "文库已是最新");
      lastError = "";
    } catch (error) {
      if (stale()) return;
      if (manual || lastError !== error.message) toast("刷新文库失败，已保留窗口内容。"+error.message);
      lastError = error.message;
    } finally {
      checking = false;
      refresh.disabled = false;
    }
  }
  refresh.onclick = () => check(true);
  function schedule() {
    clearTimeout(focusTimer);
    focusTimer = setTimeout(() => check(), 180);
  }
  window.addEventListener("focus", schedule);
  document.addEventListener("visibilitychange", schedule);
  setInterval(() => check(), 5000);

  function compareWithDisk() {
    run(async () => {
      const disk = await api("doc?path=" + encodeURIComponent(current.path));
      const view = $("compare-view");
      compare.dataset.revision = disk.revision;
      renderDocumentDiff(view, $("compare-stats"), windowDraft(), disk, "当前窗口", "磁盘新版");
      $("compare-note").textContent = dirty ? "当前窗口有未保存的修改" : "";
      show("compare-file");
      view.scrollTop = 0;
      view.focus({preventScroll:true});
    }, false);
  }
  function reload(expected) {
    const load = () => run(async () => {
      const doc = await api("doc?path=" + encodeURIComponent(current.path));
      if (expected && doc.revision !== expected) {
        showExternalChange(false, doc.revision);
        toast("磁盘文件又有更新，请重新查看差异");
        return;
      }
      await openDoc(doc.path, 0, "", doc);
      toast("已载入磁盘上的新版");
    }, false);
    if (!dirty) return load();
    ask({title:"放弃窗口中的修改？", text:"载入新版会丢弃尚未保存的内容。想保留两份文稿，可以先另存为草稿。",
      ok:"放弃修改并载入", danger:true}, load);
  }
  $("external-copy").onclick = offerDraftCopy;
  $("external-compare").onclick = compareWithDisk;
  $("save").onclick = () => {
    if (banner.hidden) save().catch(report);
    else if (!dirty && !$("external-compare").hidden) compareWithDisk();
    else offerDraftCopy();
  };
  $("external-reload").onclick = () => reload(banner.dataset.revision);
  $("modal-compare").onclick = () => { $("modal").close(); compareWithDisk(); };
  $("compare-copy").onclick = () => { compare.close(); offerDraftCopy(); };
  $("compare-reload").onclick = () => { compare.close(); reload(compare.dataset.revision); };
  compare.onclose = () => { if (!compare.open) $("compare-view").replaceChildren(); };
})();
