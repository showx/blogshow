"use strict";

const {test} = require("node:test");
const assert = require("node:assert/strict");
const {readFileSync} = require("node:fs");
const {join} = require("node:path");
const {runInNewContext} = require("node:vm");
const script = readFileSync(join(__dirname, "../src/gui_navigation.js"), "utf8");
const {resolveArticle, DocumentTrail} = runInNewContext(script + "\n({resolveArticle, DocumentTrail})", {URL});
const links = {
  origin: "https://example.org",
  items: [
    {path:"post.md",href:"/notes/posts/a/",preview_href:"/notes/posts/a/",aliases:["/notes/300.html"]},
    {path:"draft.md",href:"",preview_href:"/notes/posts/draft/",aliases:[]},
    {path:"page.md",href:"/notes/%E6%B5%B7/",preview_href:"/notes/sea/",aliases:[]}
  ]
};

test("local links resolve at the published post URL, including aliases, drafts and fragments", () => {
  const visit = href => resolveArticle(links, "post.md", href);
  assert.equal(visit("../../海/index.html?test#here").path, "page.md");
  assert.equal(visit("/notes/%e6%b5%b7/#here").fragment, "here");
  assert.equal(visit("https://example.org/notes/300.html").path,"post.md");
  assert.equal(visit("../draft/").path,"draft.md");
  assert.equal(visit("/notes/sea/").path,"page.md");
  assert.equal(visit("/notes/海").path,"page.md");
  assert.equal(resolveArticle(links, "draft.md", "../a/").path, "post.md");
});

test("external, malformed and non-article destinations cannot open a source", () => {
  for (const url of ["", "javascript:alert(1)", "//evil.test/notes/300.html", "https://example.org@evil.test/notes/海/",
    "mailto:user@example.org", "/notes/%ZZ", "/notes/", "/notes/posts%2Fa/", "/notes/nope/"]) {
    assert.equal(resolveArticle(links, "post.md", url), undefined);
  }
});

test("back and forward visits survive refresh, branch on a new open, and drop missing articles", () => {
  const trail = new DocumentTrail();
  for (const p of ["a","b","b","c"]) trail.visit(p);
  assert.equal(trail.target(-1),"b");
  trail.visit("b",-1);
  assert.equal(trail.target(1),"c");
  trail.prune([{path:"a"},{path:"b"},{path:"c"}]);
  trail.visit("c",1);
  trail.visit("b",-1);
  trail.visit("d");
  assert.equal(trail.target(1), undefined);
  trail.prune([{path:"a"},{path:"d"}]);
  assert.equal(trail.target(-1),"a");
  for (let i = 0; i < 120; i++) trail.visit(String(i));
  assert.equal(trail.target(0),"119");
  assert.equal(trail.target(-100),undefined);
});

const refresh = runInNewContext(script + "\nrefreshedLibrary");
test("refresh fetches only changed documents and preserves untouched entries and the open draft", async () => {
  const retained = {path:"b", revision:"1", date:"2026-01-03"};
  const open = {path:"a", revision:"1", date:"2026-01-02", body:"窗口未保存内容"};
  const library = {root:"/blog", posts:[open, retained], pages:[{path:"old",revision:"1"}]};
  const read = async path => ({path, revision:"2", title:path, is_page:path==="new", date:"2026-01-04",
    body:"在其他地方保存", summary:"", excerpt:"自动摘要"});
  const untouched = () => assert.fail("unexpected read");
  assert.equal(await refresh(library, {a:"1",b:"1",old:"1"}, untouched, untouched), null);
  const next = await refresh(library, {a:"2",b:"1",new:"2"}, read, untouched);
  assert.equal(next.posts[1], retained);
  assert.equal(next.posts[0].body, "在其他地方保存");
  assert.equal(next.posts[0].summary, "自动摘要");
  assert.equal(next.pages.length, 1);
  assert.equal(next.pages[0].path, "new");
  assert.equal(open.body, "窗口未保存内容");
  assert.equal(library.pages[0].path, "old");
  const removed = await refresh(library, {b:"1"}, untouched, untouched);
  assert.equal(removed.posts[0], retained);
  assert.equal(removed.pages.length, 0);
  const many = Object.fromEntries(Array.from({length:30},(_,i)=>[String(i),"3"]));
  assert.equal(await refresh(library, many, untouched, () => "single request"), "single request");
});
