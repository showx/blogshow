"use strict";

(() => {
  const versions = $("versions"), list = $("version-list"), view = $("version-view");
  const controls = versions.querySelector(".version-controls");
  const backup = $("checkpoint"), restore = $("restore-version"), copy = $("copy-version");
  let selected, comparing = false, request = 0;
  const ref = () => ({path:current.path, revision:current.revision});
  const stamp = date => new Date(date).toLocaleString("zh-CN", {
    year:"numeric", month:"2-digit", day:"2-digit", hour:"2-digit", minute:"2-digit", second:"2-digit", hour12:false
  });
  function display(compare) {
    if (!selected) return;
    const doc = selected.doc;
    comparing = compare;
    $("version-source").setAttribute("aria-pressed", !compare);
    $("version-diff").setAttribute("aria-pressed", compare);
    view.classList.toggle("comparing", compare);
    $("version-stats").textContent = selected.item.chars.toLocaleString() + " 字";
    if (compare) renderDocumentDiff(view, $("version-stats"), doc, windowDraft(), "所选版本", "当前文稿");
    else {
      const byline = [doc.date,doc.category,...doc.tags.map(tag=>"#"+tag),doc.draft ? "草稿" : ""].filter(Boolean).join("　");
      view.innerHTML = '<h3>' + escapeHTML(doc.title) + '</h3><p class="version-byline">' +
        escapeHTML(byline) + '</p>' + (doc.summary ? '<p class="version-summary">' + escapeHTML(doc.summary) + '</p>' : "") +
        '<pre>' + escapeHTML(doc.body || "正文为空") + '</pre>';
    }
    view.scrollTop = 0;
  }
  $("version-source").onclick = () => display(false);
  $("version-diff").onclick = () => display(true);
  list.onkeydown = event => {
    if (!["ArrowUp","ArrowDown"].includes(event.key)) return;
    event.preventDefault();
    const next = event.key === "ArrowUp" ? event.target.previousElementSibling : event.target.nextElementSibling;
    if (next) { next.focus(); next.click(); }
  };

  async function select(item, button) {
    const id = ++request;
    selected = null;
    copy.disabled = restore.disabled = true;
    list.querySelector("[aria-current]")?.removeAttribute("aria-current");
    button.setAttribute("aria-current","true");
    versions.querySelector(".error").textContent = "";
    view.textContent = "";
    try {
      const doc = await api("history?" + new URLSearchParams({path:current.path, id:item.id}));
      if (id !== request || !versions.open) return;
      selected = {doc,item};
      controls.hidden = copy.disabled = restore.disabled = false;
      display(comparing);
    } catch (error) {
      if (id !== request || !versions.open) return;
      controls.hidden = true;
      report(error);
    }
  }
  async function populate({items}) {
    list.replaceChildren();
    controls.hidden = copy.disabled = restore.disabled = true;
    selected = null;
    if (!items.length) {
      list.innerHTML = '<p class="empty-state">暂无历史记录</p>';
      view.innerHTML = '<div class="empty-state"><b>还没有历史版本</b><p>下次保存时会自动备份旧稿，也可以现在保存一个版本。</p></div>';
      return;
    }
    for (const item of items) {
      const button = document.createElement("button");
      const kind = item.manual ? "手动保存" : item.rolling ? "上次保存" : "自动备份";
      button.innerHTML = '<time>' + stamp(item.saved_at) + '</time><small>' + kind + ' · ' + item.chars.toLocaleString() + ' 字</small>';
      button.title = item.title;
      button.onclick = () => select(item, button);
      list.append(button);
    }
    list.scrollTop = 0;
    await select(items[0], list.firstElementChild);
  }
  $("open-history").onclick = () => {
    if (!current) return;
    run(async () => {
      const result = await api("history?" + new URLSearchParams({path:current.path}));
      comparing = false;
      $("version-file").title = $("version-file").textContent = current.title;
      show("versions");
      await populate(result);
    });
  };
  versions.onclose = () => {
    request++;
    selected = null;
    view.replaceChildren();
    list.replaceChildren();
  };
  function saveVersion() {
    if (!current) return;
    run(async () => {
      const result = await api("history",ref());
      if (versions.open) {
        comparing = false;
        await populate(result);
      } else toast("已保存当前版本");
    });
  }
  backup.onclick = saveVersion;
  shortcuts.push(["版本历史","⌘⇧H", () => $("open-history").click()],["保存当前版本","⌘⇧S",saveVersion]);
  copy.onclick = () => {
    if (!selected) return;
    const doc = selected.doc;
    ask({title:"另存为草稿", label:"副本标题", value:doc.title + "（副本）", ok:"保存草稿"},
      title => run(async () => {
        const data = await api("copy", {...doc, title, is_page:current.is_page});
        versions.close();
        await boot(data.path);
        toast("已另存为草稿，原稿保持不变");
      }));
  };
  restore.onclick = () => {
    if (!selected) return;
    const {item} = selected;
    const payload = {...ref(),id:item.id};
    ask({title:"恢复这个版本？", text:"将恢复 " + stamp(item.saved_at) + " 的正文和文稿属性。\n当前内容会先备份，草稿勾选状态保持不变。", ok:"恢复版本"},
      () => run(async () => {
        const data = await api("history/restore", payload);
        versions.close();
        await boot(data.path);
        toast("已恢复版本，恢复前的文稿仍可在历史中查看");
      }));
  };
})();

(() => {
  const dialog = $("preflight"), result = $("check-result"), issues = $("check-issues");
  const confirm = $("check-confirm"), again = $("check-again"), target = $("check-target");
  const missingTarget = data => !data.repository || !data.url ||
    /^http:\/\/127\.0\.0\.1:8080$|yourname\.github\.io/.test(data.url);
  const formatSize = size => size < 1024 ? size+" B" : size < 1048576 ?
    Math.ceil(size/1024)+" KB" : (size/1048576).toFixed(1)+" MB";
  async function editTarget() {
    dialog.close();
    await settings();
    $("publishing").open = true;
    const fields = $("settings-form").elements;
    fields[fields.url.value ? "repository" : "url"].focus();
  }
  function locate(issue) {
    run(async () => {
      dialog.close();
      await boot(issue.path);
      if (current?.path !== issue.path) throw Error("文稿已移动，请重新检查。");
      if (issue.term && box.value.includes(issue.term)) window.openDocumentFind(issue.term);
      else if (current.cover && issue.message.includes(current.cover)) {
        requestAnimationFrame(() => { $("properties").click(); $("cover").select(); });
      } else if (app.dataset.mode === "read") setMode("split");
    });
  }
  function showReport(data) {
    const count = data.issues.length;
    result.className = count ? "attention" : "passed";
    result.innerHTML = icon(count ? "alert" : "check") +
      (count ? "有 " + count + " 处需要查看" : "未发现本地引用问题");
    $("check-size").textContent = data.posts + " 篇文章，" + data.pages + " 个独立页面，排除 " +
      data.drafts + " 篇草稿。共 " + data.files + " 个文件，约 " + formatSize(data.bytes) + "。";
    for (const issue of data.issues) {
      const row = document.createElement(issue.path ? "button" : "div");
      row.className = "issue";
      row.innerHTML = '<span><strong>' + escapeHTML(issue.title || "站点文件") + '</strong><small>' +
        escapeHTML(issue.message) + '</small></span>';
      if (issue.path) {
        row.title = "打开 " + issue.path;
        row.innerHTML += icon("right");
        row.onclick = () => locate(issue);
      }
      issues.append(row);
    }
    target.hidden = false;
    const missing = missingTarget(data);
    $("check-url").textContent = data.url === "http://127.0.0.1:8080" ? "未设置" : data.url;
    $("check-repo").textContent = data.repository.replace(/^(https?:\/\/)[^/]*@/i,"$1") || "未设置";
    $("check-branch").textContent = data.branch;
    confirm.textContent = missing ? "设置发布目标" : "确认发布";
    confirm.hidden = false;
    confirm.onclick = missing ? () => editTarget().catch(report) : () => {
      const publish = () => run(async () => {
        confirm.disabled = again.disabled = $("close-check").disabled = true;
        confirm.textContent = "正在发布…";
        try {
          const response = await api("publish",{check_id:data.check_id});
          dialog.close();
          toast(response.message);
        } finally {
          confirm.hidden = true;
          confirm.disabled = again.disabled = $("close-check").disabled = false;
        }
      });
      if (count) ask({title:"仍要发布？", text:"检查中还有 " + count + " 处提示，发布后可能会显示失效的图片或链接。", ok:"继续发布"},publish);
      else publish();
    };
  }
  function check(beforePublish) {
    run(async () => {
      if (beforePublish && missingTarget(await api("settings"))) {
        await settings("发布前请填写实际站点地址和发布仓库。");
        return;
      }
      target.hidden = confirm.hidden = again.hidden = true;
      $("close-check").disabled = true;
      $("check-size").textContent = "";
      dialog.querySelector(".error").textContent = "";
      issues.replaceChildren();
      result.className = "working";
      result.textContent = "正在生成不含草稿的站点，检查本地引用…";
      if (!dialog.open) show("preflight");
      try {
        showReport(await api("preflight",{}));
      } catch (error) {
        result.className = "attention";
        result.textContent = "未能完成检查";
        throw error;
      } finally {
        $("close-check").disabled = again.hidden = false;
      }
    });
  }
  $("edit-target").onclick = () => editTarget().catch(report);
  $("check-site").onclick = again.onclick = () => check(false);
  $("publish").onclick = () => check(true);
})();
