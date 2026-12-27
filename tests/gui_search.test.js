"use strict";

const {test} = require("node:test");
const assert = require("node:assert/strict");
const {readFileSync} = require("node:fs");
const {join} = require("node:path");
const {runInNewContext} = require("node:vm");
const script = readFileSync(join(__dirname, "../src/gui_search.js"), "utf8");
const query = runInNewContext(script + "\nlibraryQuery");
const note = {
  title:"工作台", summary:"书桌布置", category:"随笔", date:"2026-10-02",
  tags:["室内", "旅行"], body:"开头\n\n" + "第一段。".repeat(150) + "\n🌊在海边看日出。\n\nCode [x] <img src=bad>"
};

test("all words must match, across tags, title, category, summary, date and body", () => {
  const q = query("工作  布置 随笔 10-02 旅行 海边 CODE");
  assert(q.matches(note));
  assert(!q.matches({...note, body:"Code"}));
  assert.equal(q.excerpt(note).term, "海边");
  assert.equal(q.excerpt(note).text, "🌊在海边看日出。");
  assert.equal(query("code").excerpt(note).term, "Code");
  assert.equal(query("旅行").excerpt(note).text, "#旅行");
});

test("match literal punctuation and escape highlights and surrounding HTML", () => {
  const q = query("[x] <img");
  assert(q.matches(note));
  assert.equal(q.highlight(q.excerpt(note).text), "Code <mark>[x]</mark> <mark>&lt;img</mark> src=bad&gt;");
  assert.equal(query(" ").highlight('<script> & "'), "&lt;script&gt; &amp; &quot;");
  assert(!query(".*").matches(note));
  assert(query(".*").matches({...note, body:".*"}));
});

test("the saved copy replaces a cached search result without a rescan of other drafts", () => {
  const q = query("日出");
  const other = {...note, title:"同一篇"};
  assert(q.matches(note));
  assert(q.matches(other));
  assert(!q.matches({...note, body:"夕阳"}));
  assert(q.matches(other));
});
