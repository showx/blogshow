"use strict";

const {test} = require("node:test");
const assert = require("node:assert/strict");
const {frameFor, position, zoomAt} = require("../src/gui_viewer.js");

test("fit shows the whole image without blowing up small images", () => {
  for (const [width, height, expected] of [[1200,500,.5],[800,1600,.25],[100,50,1],[30000,500,.02]]) {
    const frame = frameFor(width,height,600,400);
    assert.equal(frame.fit, expected);
    assert.deepEqual(position(frame,frame.fit,123,-456), {scale:expected, x:0, y:0, canPan:false});
  }
});

test("scalable illustrations can fill the viewport without exceeding the zoom limit", () => {
  assert.equal(frameFor(270,150,1080,800,true).fit,4);
  assert.equal(frameFor(10,10,1080,800,true).fit,8);
});

test("zoom keeps the pixel under the pointer anchored until reaching a limit", () => {
  const frame = frameFor(1000,800,500,400);
  const fit = position(frame,frame.fit);
  const actual = zoomAt(frame,fit,1,113,-43);
  assert.deepEqual(actual, {scale:1, x:-113, y:43, canPan:true});
  assert.deepEqual(zoomAt(frame,actual,.5,113,-43), fit);
  assert.equal(zoomAt(frame,actual,100).scale, 8);
  assert.equal(zoomAt(frame,fit,.0001).scale, .1);
});

test("pan and resize stop at the image edges along each axis independently", () => {
  const frame = frameFor(1300,200,600,400);
  const edge = position(frame,1,-800,900);
  assert.deepEqual(edge, {scale:1, x:-350, y:0, canPan:true});
  const wide = frameFor(1300,200,1400,500);
  assert.deepEqual(zoomAt(wide,edge,1), {scale:1, x:0, y:0, canPan:false});
});
