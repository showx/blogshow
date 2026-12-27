"use strict";

(() => {
  const quote = /^[ \t]*(?:>[ \t]*)+/;
  const list = /^([ \t]*)([-+*]|\d{1,9}[.)])([ \t]+)(?:\[[ xX]\]([ \t]+|$))?/;
  const indented = /^(?: {4}| {0,3}\t)/;
  const lineStart = (text, pos) => pos ? text.lastIndexOf("\n", pos - 1) + 1 : 0;
  function lineEnd(text, pos) {
    const end = text.indexOf("\n", pos);
    return end < 0 ? text.length : end;
  }

  // Match the opening marker's character, length and quote depth. A shorter
  // fence inside a longer example is content, not the end of the example.
  function inCode(before, line, prefix) {
    if (!indented.test(line) && !/(`{3}|~{3})/.test(before)) return false;
    let fence, nested = false;
    for (const raw of before.split("\n")) {
      const prefix = raw.match(quote)?.[0] || "";
      const depth = prefix.split(">").length - 1;
      const content = raw.slice(prefix.length);
      if (fence && depth < fence.depth) fence = null;
      if (fence) {
        const close = content.trim();
        if (depth === fence.depth && close.startsWith(fence.marker) && /^(`+|~+)$/.test(close)) fence = null;
        continue;
      }
      const open = content.replace(list, "").trimStart().match(/^(`{3,}|~{3,})(.*)$/);
      if (open && !(open[1][0] === "`" && open[2].includes("`"))) {
        fence = {marker:open[1], depth};
        nested = false;
      } else if (raw.trim() && !indented.test(raw)) {
        nested = !depth && list.test(content);
      }
    }
    if (fence && prefix.split(">").length - 1 >= fence.depth) return true;
    return !nested && indented.test(line);
  }

  function continueLine(event, text, pos) {
    const from = lineStart(text, pos), to = lineEnd(text, pos);
    const line = text.slice(from, to);
    const prefix = line.match(quote)?.[0] || "";
    const content = line.slice(prefix.length);
    const item = content.match(list);
    if (!item && !prefix) return;
    const body = content.slice(item?.[0].length || 0);
    if (pos < to - body.length || /^(`{3,}|~{3,})/.test(body)) return;
    if (/^\s*(?:(?:-\s*){3,}|(?:\*\s*){3,})$/.test(content)) return;
    if (inCode(text.slice(0, Math.max(0, from - 1)), line, prefix)) return;

    event.preventDefault();
    if (!body.trim()) {
      // Leave the enclosing quote in place when the inner list ends.
      const keep = item ? prefix : prefix.slice(0, prefix.lastIndexOf(">")).trimEnd();
      const rest = keep && !item ? keep + " " : keep;
      insert(rest, rest.length, 0, from, to);
      return;
    }
    let next = prefix.endsWith(">") ? prefix + " " : prefix;
    if (item) {
      const [, indent, marker, spacing, checkbox] = item;
      const number = marker.slice(0, -1);
      const bullet = number ? String(Number(number) + 1).padStart(number.length, "0") + marker.at(-1) : marker;
      next += indent + bullet + spacing;
      if (checkbox !== undefined) next += "[ ]" + checkbox;
    }
    insert("\n" + next);
  }

  function indentSelection(event, text, start, end) {
    // Do not include the next line when the selection stops in column one.
    const from = lineStart(text, start), to = lineEnd(text, end - 1);
    const original = text.slice(from, to);
    const direction = box.selectionDirection;
    let offset = from, left = start, right = end;
    const result = original.split("\n").map(line => {
      const remove = event.shiftKey ? (line.match(/^(?: {1,2}|\t)/)?.[0].length || 0) : 0;
      const add = event.shiftKey || !line ? "" : "  ";
      if (offset === from) left += add.length - Math.min(remove, start - offset);
      right += add.length - Math.min(remove, end - offset);
      offset += line.length + 1;
      return add + line.slice(remove);
    }).join("\n");
    if (result === original) return;
    event.preventDefault();
    // One edit keeps the entire selection in a single native undo step.
    insert(result, left - from, right - left, from, to);
    if (direction === "backward") box.setSelectionRange(left, right, direction);
  }

  box.addEventListener("keydown", event => {
    if (event.defaultPrevented || event.isComposing || event.keyCode === 229 || editing ||
        event.ctrlKey || event.metaKey || event.altKey || busy || !current || box.readOnly || box.disabled) return;
    const start = box.selectionStart, end = box.selectionEnd;
    if (event.key === "Enter" && !event.shiftKey && start === end) continueLine(event, box.value, start);
    if (event.key === "Tab" && start !== end) indentSelection(event, box.value, start, end);
  });
})();
