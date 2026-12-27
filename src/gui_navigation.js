"use strict";

// The editor iframe has its own loopback origin. Resolve relative URLs using
// the article's real location instead, without fetching the destination.
function resolveArticle({origin, items}, path, href) {
  const source = items.find(item => item.path === path);
  if (!source || !href.trim()) return;
  try {
    const from = new URL(source.href || source.preview_href, origin);
    const to = new URL(href, from);
    if (!["http:", "https:"].includes(to.protocol) || to.origin !== from.origin) return;
    // Decode per path component, so %2F never matches a separator.
    const key = pathname => pathname.replace(/\/(?:index\.html)?$/, "").split("/")
      .map(part => encodeURIComponent(decodeURIComponent(part))).join("/");
    const wanted = key(to.pathname);
    const matches = route => route && key(route) === wanted;
    const item = items.find(doc => matches(doc.href) || doc.aliases.some(matches))
      || items.find(doc => matches(doc.preview_href));
    if (item) return {path:item.path, fragment:to.hash.slice(1)};
  } catch {
    // Malformed URLs in Markdown cannot navigate the embedded webview.
  }
}

// Only record a visit once the editor successfully opens the document.
class DocumentTrail {
  constructor() {
    this.paths = [];
    this.index = -1;
  }
  target(step) { return this.paths[this.index + step]; }
  visit(path, step = 0) {
    if (step && path === this.target(step)) this.index += step;
    else if (path && path !== this.target(0)) {
      this.paths.splice(this.index + 1, Infinity, path);
      if (this.paths.length > 100) this.paths.shift();
      this.index = this.paths.length - 1;
    }
  }
  prune(docs) {
    const present = new Set(docs.map(item => item.path));
    const previous = this.paths;
    const index = this.index;
    this.paths = [];
    this.index = -1;
    previous.forEach((path, i) => {
      if (present.has(path) && path !== this.paths.at(-1)) this.paths.push(path);
      if (i === index) this.index = this.paths.length - 1;
    });
  }
}

// Refresh the index without rebuilding search data for untouched documents.
// When a whole folder changes, a single session request is cheaper than
// fetching a long list of individual files.
async function refreshedLibrary(library, revisions, fetchDoc, fetchLibrary) {
  const docs = [...library.posts, ...library.pages];
  const known = new Map(docs.map(item => [item.path, item.revision]));
  const paths = Object.keys(revisions);
  const changed = paths.filter(path => known.get(path) !== revisions[path]);
  if (!changed.length && paths.length === docs.length) return null;
  if (changed.length > 8) return fetchLibrary();
  const updates = await Promise.all(changed.map(fetchDoc));
  const index = new Map(updates.map(doc => [doc.path, doc]));
  const retain = item => Object.hasOwn(revisions, item.path) && !index.has(item.path);
  const posts = library.posts.filter(retain), pages = library.pages.filter(retain);
  for (const doc of updates) {
    (doc.is_page ? pages : posts).push({...doc, summary:doc.excerpt});
  }
  posts.sort((a,b) => b.date.localeCompare(a.date) || a.path.localeCompare(b.path));
  pages.sort((a,b) => a.title.localeCompare(b.title, "zh-CN"));
  return {root:library.root, posts, pages};
}
