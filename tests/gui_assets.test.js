"use strict";

const {test} = require("node:test");
const assert = require("node:assert/strict");
const {filterFiles, markdownFor} = require("../src/gui_assets.js");
const draft = {path:"posts/a.md", title:"台湾散步", draft:true};
const page = {path:"pages/about.md", title:"关于", draft:false};
const files = [
  {name:"10.jpg", search:"夏天/10.jpg 台湾散步", refs:[draft], bytes:300, kind:"image"},
  {name:"3.mp4", search:"夏天/3.mp4 台湾散步 关于", refs:[draft,page], bytes:420, kind:"video"},
  {name:"2.jpg", search:"夏天/2.jpg", refs:[], bytes:120, kind:"image"},
  {name:"1.png", search:"café/1.png 站点头像", refs:[{path:"",draft:false}], bytes:240, kind:"image"}
];
const names = options => filterFiles(files,{kind:"all",query:"",path:draft.path,...options}).map(f=>f.name);

test("media scopes distinguish unused files, exclusive drafts, mixed references and avatars", () => {
  assert.deepEqual(names({usage:"unused"}),["2.jpg"]);
  assert.deepEqual(names({usage:"current"}),["10.jpg","3.mp4"]);
  assert.deepEqual(names({usage:"drafts"}),["10.jpg"]);
  assert.deepEqual(names({usage:"used",kind:"image"}),["10.jpg","1.png"]);
  assert.deepEqual(names({query:"夏天 MP4 散步"}),["3.mp4"]);
  assert.deepEqual(names({query:"cafe\u0301"}),["1.png"]);
});

test("file size and numeric name sorting keep the original recent order available", () => {
  assert.deepEqual(names({sort:"size"}),["3.mp4","10.jpg","1.png","2.jpg"]);
  assert.deepEqual(names({sort:"name"}),["1.png","2.jpg","3.mp4","10.jpg"]);
  assert.deepEqual(names({sort:"recent"}),["10.jpg","3.mp4","2.jpg","1.png"]);
});

test("per-insertion captions escape Markdown, allow blank text and keep encoded file paths", () => {
  const file = {cover:"/media/test%20%23.svg", markdown:"before"};
  assert.equal(markdownFor(file), "before");
  assert.equal(markdownFor({...file,caption:"   "}),"\n![](</media/test%20%23.svg>)\n");
  assert.equal(markdownFor({...file,caption:" [海边] *晨光*\n<img> "}),
    "\n![\\[海边\\] \\*晨光\\* \\<img\\>](</media/test%20%23.svg>)\n");
});
