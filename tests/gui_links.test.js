"use strict";

const {test} = require("node:test");
const assert = require("node:assert/strict");
const {markdownLink} = require("../src/gui_links.js");

test("article and manual links keep their site prefix, encoded path, query and anchor", () => {
  for (const path of [
    "/blog/posts/%E7%AC%94%E8%AE%B0/", "../关于/", "./old.html", "#小节",
    "https://example.org/article?a=1&b=2#more", "mailto:me@example.org"
  ]) assert.equal(markdownLink(" 参考 ", " " + path + " "), "[参考](" + path + ")");
  assert.equal(markdownLink("", "#标题"), "[#标题](#标题)");
});

test("plain text labels and unusual destinations cannot break out of a Markdown link", () => {
  const label = "[a] \\ *b* <br>\n链接";
  assert.equal(markdownLink(label,"../a b)(test)"),
    "[\\[a\\] \\\\ \\*b\\* \\<br\\> 链接](../a%20b\\)\\(test\\))");
  assert.equal(markdownLink("查询", "/?x=&copy;"), "[查询](/?x=&amp;copy;)");
});

test("malformed destinations and unsafe protocols are rejected before insertion", () => {
  for (const path of [
    " ", "https://", "http:missing-slashes", "mailto:", "file:///tmp/file", "data:text/html,<b>",
    "Javascript:alert(1)", "java\tscript:alert(1)", "javascript&colon;alert(1)",
    "javascript\\:alert(1)", "java&#x73;cript:alert(1)"
  ]) assert.throws(() => markdownLink("链接", path), /有效/, path);
});
