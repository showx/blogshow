"use strict";

const { test } = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const { Script } = require("node:vm");
const typing = new Script(readFileSync(join(__dirname, "../src/gui_typing.js"), "utf8"));

// Exercise the editor listener without a WebView, real files, timers or API calls.
function editor(value, start = value.length, end = start, state = {}) {
  let keydown, edits = 0;
  const box = {
    value, selectionStart:start, selectionEnd:end,
    addEventListener(name, callback) { assert.equal(name, "keydown"); keydown = callback; },
    setSelectionRange(left, right, direction = "forward") {
      this.selectionStart = left;
      this.selectionEnd = right;
      this.selectionDirection = direction;
    },
    press(key = "Enter", modifiers = {}) {
      let handled = false;
      const before = edits;
      keydown({key, ...modifiers, preventDefault() { handled = true; }});
      assert.equal(edits - before, handled ? 1 : 0, "one editor transaction per handled key");
      return handled;
    }
  };
  function insert(text, skip = text.length, length = 0, from = box.selectionStart, to = box.selectionEnd) {
    ++edits;
    box.value = box.value.slice(0, from) + text + box.value.slice(to);
    box.setSelectionRange(from + skip, from + skip + length);
  }
  typing.runInNewContext({box, insert, editing:false, busy:false, current:true, ...state});
  return box;
}

test("continue list, task and quote markers with their existing spacing", () => {
  for (const [line, suffix] of [
    ["- 文字", "- "], ["  * 项目", "  * "], ["+  标题", "+  "],
    ["9. 例子", "10. "], ["002) 例子", "003) "],
    ["- [x] 完成", "- [ ] "], ["+ [X] 完成", "+ [ ] "], ["2. [ ] 待办", "3. [ ] "],
    ["> 引用", "> "], [">>引文", ">> "], ["> > 1. [x] 完成", "> > 2. [ ] "],
    ["- 一级\n    - 二级", "    - "], ["~~~\n- 示例\n~~~\n- 正文", "- "]
  ]) {
    const box = editor(line);
    assert.ok(box.press(), line);
    assert.equal(box.value, line + "\n" + suffix);
    assert.equal(box.selectionStart, box.value.length);
  }
  const middle = editor("1. 左右\n尾行", 4);
  middle.press();
  assert.equal(middle.value, "1. 左\n2. 右\n尾行");
  assert.equal(middle.selectionStart, 8);
});

test("empty items exit one level without touching neighbouring lines", () => {
  for (const [line, keep] of [
    ["- ", ""], ["1) ", ""], ["  - [ ] ", ""], ["> ", ""], ["> > ", "> "], ["> - ", "> "]
  ]) {
    const box = editor("上文\n" + line + "\n下文", 3 + line.length);
    assert.ok(box.press(), line);
    assert.equal(box.value, "上文\n" + keep + "\n下文");
    assert.equal(box.selectionStart, 3 + keep.length);
  }
});

test("ordinary newlines, code blocks and input method events are native", () => {
  for (const text of [
    "", "正文", "2025.12.31", "- - -", "* * *", "    - 示例", "\t> 示例",
    "```md\n- 示例", "````\n```\n1. 示例", "~~~\n```\n> 示例", "> ```\n> - 示例",
    "- ```rust", "- ```\n  - 示例"
  ]) assert.equal(editor(text).press(), false, text);
  for (const event of [{isComposing:true}, {keyCode:229}, {defaultPrevented:true}, {altKey:true}, {ctrlKey:true}, {metaKey:true}]) {
    assert.equal(editor("- abc").press("Enter", event), false);
    assert.equal(editor("x", 0, 1).press("Tab", event), false);
  }
  assert.equal(editor("- abc", 1).press(), false);
  assert.equal(editor("- abc", 2, 5).press(), false);
  assert.equal(editor("- abc").press("Enter", {shiftKey:true}), false);
  assert.equal(editor("- abc", 5, 5, {editing:true}).press(), false);
});

test("Tab and Shift+Tab preserve partial, backwards and newline-boundary selections", () => {
  const box = editor("ab\ncd\nef", 1, 6);
  box.selectionDirection = "backward";
  assert.ok(box.press("Tab"));
  assert.equal(box.value, "  ab\n  cd\nef");
  assert.deepEqual([box.selectionStart, box.selectionEnd, box.selectionDirection], [3, 10, "backward"]);
  assert.ok(box.press("Tab", {shiftKey:true}));
  assert.equal(box.value, "ab\ncd\nef");
  assert.deepEqual([box.selectionStart, box.selectionEnd], [1, 6]);
  const mixed = editor("\tone\n\n two\n  three", 0, 12);
  mixed.press("Tab", {shiftKey:true});
  assert.equal(mixed.value, "one\n\ntwo\nthree");
  assert.deepEqual([mixed.selectionStart, mixed.selectionEnd], [0, 9]);
  assert.equal(editor("text").press("Tab"), false);
  assert.equal(editor("text").press("Tab", {shiftKey:true}), false);
  assert.equal(editor("text", 0, 4).press("Tab", {shiftKey:true}), false);
});
