"use strict";

const escapeHTML = text => String(text ?? "").replace(/[&<>"]/g, c => ({"&":"&amp;", "<":"&lt;", ">":"&gt;", '"':"&quot;"}[c]));

// Each loaded/saved item is a new object. The index follows the lifetime of
// the open library and never needs to be written into the blog folder.
const indexedText = new WeakMap();
function searchText(item) {
  if (!indexedText.has(item)) {
    const meta = [item.title, item.category, item.date, ...item.tags].join(" ").toLowerCase();
    indexedText.set(item, {meta, summary:item.summary.toLowerCase(), body:item.body.toLowerCase()});
  }
  return indexedText.get(item);
}

function libraryQuery(value) {
  const words = [...new Set(value.toLowerCase().split(/\s+/).filter(Boolean))];
  const literal = word => word.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const pattern = words.length ? new RegExp("(" + words.map(literal).join("|") + ")", "giu") : null;

  function matches(item) {
    if (!pattern) return true;
    const {meta, summary, body} = searchText(item);
    return words.every(word => meta.includes(word) || summary.includes(word) || body.includes(word));
  }

  function excerpt(item) {
    if (!pattern) return {text:item.summary};
    const {meta, summary, body} = searchText(item);
    const term = words.find(word => !meta.includes(word) && body.includes(word) && !summary.includes(word))
      || words.find(word => !meta.includes(word) && body.includes(word));
    const source = term ? item.body : item.summary;
    const match = term ? new RegExp(literal(term), "iu").exec(source) : pattern.exec(source);
    pattern.lastIndex = 0;
    if (!match) {
      const tag = item.tags.find(tag => words.some(word => tag.toLowerCase().includes(word)));
      return {text:tag ? "#" + tag : item.summary};
    }
    const line = source.lastIndexOf("\n", match.index) + 1;
    const start = Math.max(line, match.index - 6);
    const from = /[\uDC00-\uDFFF]/.test(source[start]) ? start - 1 : start;
    const text = source.slice(from, match.index + match[0].length + 75).split("\n", 1)[0].trim();
    return {text:(from > line ? "…" : "") + text, term:term && match[0]};
  }

  // Split the original text before escaping. A query can include literal
  // Markdown syntax or HTML characters, which must never become markup.
  function highlight(text) {
    if (!pattern) return escapeHTML(text);
    return text.split(pattern).map((part, i) => i % 2 ? "<mark>" + escapeHTML(part) + "</mark>" : escapeHTML(part)).join("");
  }
  return {matches, excerpt, highlight};
}
