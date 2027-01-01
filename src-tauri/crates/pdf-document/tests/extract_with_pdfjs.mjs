// Print the text which Firefox's PDF viewer would copy from whole documents.
//
//   node extract_with_pdfjs.mjs PDFJS_BUILD_FOLDER FILE...
//
// PDFJS_BUILD_FOLDER holds pdf.mjs and pdf.worker.mjs as the installed Firefox
// ships them. The text of each page is put together as the viewer's text layer
// does: the items in their order and a line break where an item ends a line,
// without null characters and with the normalisation the viewer applies to
// copied text.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const [build, ...files] = process.argv.slice(2);
const load = (name) => import(pathToFileURL(resolve(build, name)).href);

// The viewer's library expects names which this Node may not have yet. None of
// them takes part in turning glyphs into characters.
globalThis.DOMMatrix ??= class {};
globalThis.Path2D ??= class {};
globalThis.ImageData ??= class {};
globalThis.Float16Array ??= Float32Array;
Promise.try ??= (action, ...values) => new Promise((done) => done(action(...values)));
Uint8Array.prototype.toHex ??= function toHex() {
  return Buffer.from(this).toString("hex");
};
for (const map of [Map, WeakMap]) {
  map.prototype.getOrInsertComputed ??= function getOrInsertComputed(key, compute) {
    if (!this.has(key)) this.set(key, compute(key));
    return this.get(key);
  };
  map.prototype.getOrInsert ??= function getOrInsert(key, value) {
    if (!this.has(key)) this.set(key, value);
    return this.get(key);
  };
}

const pdfjs = await load("pdf.mjs");
globalThis.pdfjsWorker = await load("pdf.worker.mjs");

const texts = {};
for (const file of files) {
  const loading = pdfjs.getDocument({ data: new Uint8Array(readFileSync(file)), verbosity: 0 });
  const document = await loading.promise;
  const pages = [];
  for (let number = 1; number <= document.numPages; number += 1) {
    const content = await (await document.getPage(number)).getTextContent();
    const text = content.items.map((item) => item.str + (item.hasEOL ? "\n" : "")).join("");
    pages.push(pdfjs.normalizeUnicode(text.replaceAll("\u0000", "")));
  }
  texts[file] = pages.join("\n");
  await loading.destroy();
}
process.stdout.write(JSON.stringify({ version: pdfjs.version, texts }));
