"use strict";
const {test} = require("node:test");
const assert = require("node:assert/strict");
const {readFileSync} = require("node:fs");
const {join} = require("node:path");
const {runInNewContext} = require("node:vm");
const source = readFileSync(join(__dirname, "../src/gui_diff.js"), "utf8");
const compare = runInNewContext(source + "\ncompareLines");

test("version comparison preserves blank lines, repeated paragraphs and unicode", () => {
  for (const [oldText, newText] of [
    ["旧段落\n\n海边🌊\n", "旧段落\n海边🌊\n新增"],
    ["甲\n甲\n乙","甲\n乙\n甲"], ["","新"], ["a\n",""], ["a\n","a"]
  ]) {
    const lines = compare(oldText,newText);
    for (const [exclude, expected] of [["add",oldText],["remove",newText]]) {
      assert.equal(lines.filter(row=>row[0]!==exclude).map(row=>row[1]).join("\n"), expected);
    }
  }
  assert.equal(compare("没变", "没变").length, 0);
});
test("very long unchanged regions are collapsed and wholesale replacements are bounded", () => {
  const prefix = "段落\n".repeat(50000);
  const result = compare(prefix+"旧",prefix+"新");
  assert.equal(result[0][0], "skip");
  assert.equal(result.length,5);
  assert.equal(compare("旧\n".repeat(2000), "新\n".repeat(2000)).length,4001);
});

test("external diff includes pending metadata, escapes both versions and caps rendered rows", () => {
  const search = readFileSync(join(__dirname, "../src/gui_search.js"), "utf8");
  const render = runInNewContext(search + "\n" + source + "\nrenderDocumentDiff");
  const view = {}, stats = {};
  const before = {title:'<img src="x">', body:"正文",draft:true, tags:["一"]};
  const after = {title:"<script>", body:"新版\n".repeat(1800),draft:false,tags:["二"]};
  render(view,stats,before,after,"当前窗口","磁盘新版");
  assert.match(stats.textContent,/3 项属性/);
  assert.match(view.innerHTML,/&lt;img/);
  assert.match(view.innerHTML,/&lt;script/);
  assert.doesNotMatch(view.innerHTML,/<img|<script/);
  assert.match(view.innerHTML,/仅显示前 1,600 行/);
  render(view,stats,before,before,"当前窗口","磁盘新版");
  assert.match(view.innerHTML,/相同/);
  assert.equal(stats.textContent,"");
});
