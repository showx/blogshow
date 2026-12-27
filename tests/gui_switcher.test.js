"use strict";

const {test} = require("node:test");
const assert = require("node:assert/strict");
const {switcherRows} = require("../src/gui_switcher.js");

const docs = [
  {path:"posts/old.md", title:"备忘", date:"2020-07-12", category:"杂记", tags:["旅行"]},
  {path:"posts/new.md", title:"旅行", date:"2025-08-01", category:"随笔", tags:["海边"]},
  {path:"posts/旅行.md", title:"春游", date:"2024-02-01", category:"出行", tags:[]},
  {path:"pages/About.md", title:"关于我", date:"2020-04-30", category:"", tags:[]},
  {path:"posts/gear.md", title:"旅行日记", date:"2025-08-03", category:"出行", tags:["C++","相机"], draft:true}
];
const shelf = {starred:["pages/About.md","posts/old.md"], recent:["posts/old.md","missing.md","posts/旅行.md"]};

test("stars and recent documents are shown once in shelf order before other documents by date", () => {
  const rows = switcherRows(docs,shelf," ");
  assert.deepEqual(rows.map(({doc,group}) => [doc.title,group]), [
    ["关于我",0],["备忘",0],["春游",1],["旅行日记",2],["旅行",2]
  ]);
  assert.equal(docs[0].title,"备忘");
  assert.deepEqual(switcherRows(docs,{starred:shelf.starred,recent:[]},"").map(row => row.group),[0,0,2,2,2]);
});

test("exact titles and prefixes outrank path and tag hits even when the latter are starred", () => {
  const titles = query => switcherRows(docs,shelf,query).map(row => row.doc.title);
  assert.deepEqual(titles("旅行"),["旅行","旅行日记","春游","备忘"]);
  assert.deepEqual(titles("  旅行  GEAR.md   出行  #c++  相机  "),["旅行日记"]);
  assert.deepEqual(titles("PAGES/ab  关于"),["关于我"]);
  assert.deepEqual(titles("旅行 2025-08-01"),["旅行"]);
  assert.deepEqual(titles(".*"),[]);
});

test("matching treats canonical Unicode spellings alike and never reads the body", () => {
  const item = {...docs[0], title:"Cafe\u0301", get body() { throw Error("unexpected full text search"); }};
  assert.equal(switcherRows([item],shelf,"CAFÉ")[0].doc,item);
  assert.equal(switcherRows([item],shelf,"missing").length,0);
});
