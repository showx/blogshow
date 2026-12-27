"use strict";

(() => {
  const clamp = (value, min, max) => Math.max(min, Math.min(max, value));
  const maxZoom = 8;
  function frameFor(width, height, viewportWidth, viewportHeight, vector = false) {
    const fit = Math.min(vector ? maxZoom : 1, viewportWidth / width, viewportHeight / height);
    return {width, height, viewportWidth, viewportHeight, fit, min:Math.min(fit, .1)};
  }
  // Offsets are measured from the center of the viewport. Keep small images
  // centered and stop at the edge of larger ones when panning or resizing.
  function position(frame, scale, x = 0, y = 0) {
    const dx = Math.max(0, (frame.width * scale - frame.viewportWidth) / 2);
    const dy = Math.max(0, (frame.height * scale - frame.viewportHeight) / 2);
    return {scale, x:dx ? clamp(x,-dx,dx) : 0, y:dy ? clamp(y,-dy,dy) : 0, canPan:dx > .01 || dy > .01};
  }
  function zoomAt(frame, view, target, px = 0, py = 0) {
    const scale = clamp(target, frame.min, maxZoom);
    const ratio = scale / view.scale;
    return position(frame, scale, px + (view.x - px) * ratio, py + (view.y - py) * ratio);
  }
  if (typeof module !== "undefined") { module.exports = {frameFor, position, zoomAt}; return; }

  const dialog = document.createElement("dialog");
  dialog.id = "viewer";
  dialog.setAttribute("aria-label","图片预览");
  dialog.innerHTML = `
    <header>
      <span id="viewer-count"></span>
      <div aria-live="polite"><strong id="viewer-name"></strong><span id="viewer-size"></span></div>
      <button id="viewer-close" title="关闭 (Esc)" aria-label="关闭图片预览" autofocus>${icon("close")}</button>
    </header>
    <button id="viewer-prev" title="上一张 (←)" aria-label="上一张">${icon("right")}</button>
    <div id="viewer-stage">
      <div id="viewer-message" role="status"><p></p><button id="viewer-retry" hidden>重新加载</button></div>
    </div>
    <button id="viewer-next" title="下一张 (→)" aria-label="下一张">${icon("right")}</button>
    <footer role="group" aria-label="图片缩放">
      <button id="viewer-out" title="缩小 (-)" aria-label="缩小">−</button>
      <span id="viewer-percent"></span>
      <button id="viewer-in" title="放大 (+)" aria-label="放大">+</button>
      <i></i>
      <button id="viewer-actual" title="原始大小 (1)">原始大小</button>
      <button id="viewer-fit" title="适应窗口 (0)">适应窗口</button>
      <button id="viewer-action" hidden></button>
    </footer>`;
  document.body.append(dialog);
  const stage = $("viewer-stage"), message = $("viewer-message"), retry = $("viewer-retry");
  const controls = dialog.querySelector("footer");
  let slides, index, image, frame, view, fitting, drag, pinch;

  function limit(button, disabled) {
    if (disabled && document.activeElement === button) $("viewer-close").focus();
    button.disabled = disabled;
  }
  function draw(next, panning = false) {
    view = next;
    image.style.transform = "translate(-50%,-50%) translate(" + view.x + "px," + view.y + "px) scale(" + view.scale + ")";
    if (panning) return;
    image.classList.toggle("pannable", view.canPan);
    $("viewer-percent").textContent = (view.scale * 100).toFixed(view.scale < .01 ? 1 : 0) + "%";
    limit($("viewer-in"),view.scale >= maxZoom);
    limit($("viewer-out"),view.scale <= frame.min);
    $("viewer-actual").setAttribute("aria-pressed", !fitting && view.scale === 1);
    $("viewer-fit").setAttribute("aria-pressed", fitting);
  }
  function resize() {
    if (!dialog.open || !frame || !stage.clientWidth || !stage.clientHeight) return;
    frame = frameFor(image.naturalWidth,image.naturalHeight,stage.clientWidth,stage.clientHeight,isVector());
    draw(fitting ? position(frame,frame.fit) : zoomAt(frame,view,view.scale));
  }
  function isVector() {
    return /\.svg(?:[?#]|$)|^data:image\/svg\+xml/i.test(slides[index].url);
  }
  new ResizeObserver(resize).observe(stage);

  function zoom(scale, event) {
    if (!view) return;
    fitting = !scale;
    if (fitting) return draw(position(frame,frame.fit));
    if (!Number.isFinite(event?.clientX) || !Number.isFinite(event?.clientY)) return draw(zoomAt(frame,view,scale));
    const rect = stage.getBoundingClientRect();
    draw(zoomAt(frame,view,scale,event.clientX - rect.left - rect.width/2,event.clientY - rect.top - rect.height/2));
  }
  function release() {
    if (image) {
      image.onload = image.onerror = null;
      image.removeAttribute("src");
      image.remove();
    }
    image = view = frame = drag = pinch = null;
    controls.hidden = true;
  }
  function display(next) {
    if (controls.contains(document.activeElement) || document.activeElement === retry) $("viewer-close").focus();
    release();
    index = (next + slides.length) % slides.length;
    const item = slides[index];
    const label = item.label || "图片 " + (index + 1);
    $("viewer-name").title = $("viewer-name").textContent = label;
    $("viewer-count").textContent = (index + 1) + " / " + slides.length;
    $("viewer-size").textContent = "";
    message.hidden = false;
    retry.hidden = true;
    message.querySelector("p").textContent = "正在载入图片…";
    const photo = image = new Image();
    photo.alt = label;
    photo.draggable = false;
    photo.hidden = true;
    photo.referrerPolicy = "no-referrer";
    photo.onerror = () => {
      if (photo !== image || !dialog.open) return;
      message.querySelector("p").textContent = "无法显示这张图片";
      retry.hidden = false;
    };
    photo.onload = () => {
      if (photo !== image || !dialog.open) return;
      const width = photo.naturalWidth, height = photo.naturalHeight;
      if (!width || !height) return photo.onerror();
      $("viewer-size").textContent = width + " × " + height;
      message.hidden = true;
      photo.hidden = controls.hidden = false;
      photo.width = width;
      photo.height = height;
      fitting = true;
      frame = frameFor(width,height,stage.clientWidth,stage.clientHeight,isVector());
      draw(position(frame,frame.fit));
    };
    stage.append(photo);
    if (item.url) photo.src = item.url;
    else photo.onerror();
  }
  window.viewImages = (items, start = 0, action) => {
    if (!items?.[start] || busy || dialog.open) return;
    slides = items.slice();
    $("viewer-prev").hidden = $("viewer-next").hidden = slides.length === 1;
    const pick = $("viewer-action");
    pick.hidden = !action;
    pick.textContent = action?.label || "";
    pick.onclick = () => {
      dialog.close();
      action?.run(index);
    };
    show(dialog.id);
    display(start);
  };
  dialog.onclose = () => {
    if (dialog.open) return;
    release();
    slides = null;
    $("viewer-action").onclick = null;
    $("viewer-name").title = $("viewer-name").textContent = "";
  };
  $("viewer-close").onclick = () => dialog.close();
  retry.onclick = () => display(index);
  $("viewer-prev").onclick = () => display(index - 1);
  $("viewer-next").onclick = () => display(index + 1);
  $("viewer-fit").onclick = () => zoom(0);
  $("viewer-actual").onclick = () => zoom(1);
  $("viewer-out").onclick = () => zoom(view.scale / 1.25);
  $("viewer-in").onclick = () => zoom(view.scale * 1.25);
  dialog.onkeydown = event => {
    if (event.isComposing || event.keyCode === 229 || event.altKey || event.ctrlKey || event.metaKey) return;
    const key = event.key;
    if (!["ArrowLeft","ArrowRight","Escape","=","+","-","0","1"].includes(key)) return;
    event.preventDefault();
    event.stopPropagation();
    if (key === "Escape") return dialog.close();
    if (key === "ArrowLeft" || key === "ArrowRight") {
      if (slides.length > 1) display(index + (key === "ArrowLeft" ? -1 : 1));
    } else if (view) {
      if (key === "1" || key === "0") zoom(Number(key));
      else zoom(key === "-" ? view.scale / 1.25 : view.scale * 1.25);
    }
  };
  stage.addEventListener("wheel", event => {
    event.preventDefault();
    if (!view || drag || pinch || !event.deltaY) return;
    const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? frame.viewportHeight : 1;
    const step = -event.deltaY * unit * (event.ctrlKey ? .01 : .0025);
    zoom(view.scale * Math.exp(clamp(step,-.5,.5)),event);
  }, {passive:false});
  // WebKit delivers a trackpad pinch as gesture events rather than wheel.
  stage.addEventListener("gesturestart", event => {
    event.preventDefault();
    pinch = view?.scale;
  });
  stage.addEventListener("gesturechange", event => {
    event.preventDefault();
    if (pinch && !drag && event.scale > 0) zoom(pinch * event.scale,event);
  });
  stage.addEventListener("gestureend", () => { pinch = null; });
  stage.ondblclick = event => {
    if (view && event.target === image) zoom(fitting ? (frame.fit === 1 ? 2 : 1) : 0, event);
  };
  stage.onclick = event => { if (event.target === stage) dialog.close(); };
  stage.onpointerdown = event => {
    if (!view?.canPan || event.target !== image || event.button !== 0 || !event.isPrimary) return;
    image.setPointerCapture(event.pointerId);
    drag = {id:event.pointerId, left:event.clientX - view.x, top:event.clientY - view.y};
  };
  stage.onpointermove = event => {
    if (event.pointerId === drag?.id)
      draw(position(frame,view.scale,event.clientX - drag.left,event.clientY - drag.top), true);
  };
  stage.onlostpointercapture = stage.onpointercancel = stage.onpointerup = event => {
    if (event.pointerId === drag?.id) drag = null;
  };
})();
