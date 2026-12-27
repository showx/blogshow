"use strict";

// Trim unchanged edges before matching paragraphs. If most of a very long
// file was replaced, show the changed block without allocating a huge table.
function compareLines(previous, current) {
  const a = previous === "" ? [] : previous.split("\n");
  const b = current === "" ? [] : current.split("\n");
  let left = 0, endA = a.length, endB = b.length;
  while (left < endA && left < endB && a[left] === b[left]) left++;
  while (endA > left && endB > left && a[endA-1] === b[endB-1]) { endA--; endB--; }
  const rows = [];
  function unchanged(from, to, before, after) {
    if (to - from <= before + after + 1) {
      for (let i=from; i<to; i++) rows.push(["same", a[i]]);
    } else {
      for (let i=from; i<from+before; i++) rows.push(["same", a[i]]);
      rows.push(["skip", "省略 " + (to - from - before - after) + " 行相同内容"]);
      for (let i=to-after; i<to; i++) rows.push(["same", a[i]]);
    }
  }
  if (left === endA && left === endB) return rows;
  unchanged(0, left, 0, 2);
  const width = endB - left + 1;
  const cells = width * (endA - left + 1);
  const table = cells <= 750000 ? new Uint32Array(cells) : null;
  if (table) {
    for (let i=endA-1; i>=left; i--) {
      for (let j=endB-1; j>=left; j--) {
        const k = (i-left)*width + (j-left);
        table[k] = a[i] === b[j] ? 1 + table[k+width+1] : Math.max(table[k+1], table[k+width]);
      }
    }
  }
  let i = left, j = left;
  while (i < endA || j < endB) {
    const k = (i-left)*width + (j-left);
    if (i < endA && j < endB && a[i] === b[j]) {
      const start = i;
      while (i < endA && j < endB && a[i] === b[j]) { i++; j++; }
      unchanged(start, i, 2, 2);
    } else if (j === endB || (i < endA && (!table || table[k+width] >= table[k+1]))) {
      rows.push(["remove", a[i++]]);
    } else {
      rows.push(["add", b[j++]]);
    }
  }
  unchanged(endA, a.length, 2, 0);
  return rows;
}

// History and external-file comparisons use the same order and escaping.
// Pass snapshots explicitly: text fields can be newer than the last save.
function renderDocumentDiff(view, stats, before, after, left, right) {
  const labels = {title:"标题", date:"日期", category:"分类", tags:"标签", summary:"摘要", cover:"封面", draft:"草稿", nav:"显示在导航栏"};
  const format = value => {
    if (Array.isArray(value)) return value.join("、") || "无";
    if (typeof value === "boolean") return value ? "是" : "否";
    return value || "无";
  };
  const changed = Object.keys(labels).filter(key =>
    (key !== "nav" || before.is_page || after.is_page) && JSON.stringify(before[key]) !== JSON.stringify(after[key]));
  const lines = compareLines(before.body, after.body);
  if (!changed.length && !lines.length) {
    stats.textContent = "";
    view.innerHTML = '<p class="empty-state">正文和文稿属性与当前版本相同</p>';
    return;
  }
  const removed = lines.filter(([type]) => type === "remove").length;
  const added = lines.filter(([type]) => type === "add").length;
  stats.textContent = (changed.length ? changed.length + " 项属性　" : "") +
    (lines.length ? "−" + removed + " 行　+" + added + " 行" : "");
  const key = '<p class="diff-key"><span>− ' + escapeHTML(left) + '</span><span>+ ' + escapeHTML(right) + '</span></p>';
  const row = (kind, text) => '<div class="diff-line ' + kind + '">' +
    '<i aria-hidden="true">' + (kind === "remove" ? "−" : kind === "add" ? "+" : "") +
    '</i><span>' + escapeHTML(text) + '</span></div>';
  const meta = changed.map(k =>
    row("remove",labels[k]+"　"+format(before[k])) + row("add",labels[k]+"　"+format(after[k]))).join("");
  const excerpt = lines.slice(0,1600).map(([kind,text]) => row(kind,text)).join("");
  view.innerHTML = key + meta + excerpt + (lines.length > 1600 ? row("skip","仅显示前 1,600 行对比。") : "");
}
