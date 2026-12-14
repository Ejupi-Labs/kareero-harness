// Element boxes and wrapped lines have no stable index when several listing
// cards become plain text. Track an actual selected character near the upper
// third of the window, including its occurrence within repeated wording.
export function visibleResultText(range: Range, words: string, top: number, bottom: number) {
  const root = range.commonAncestorContainer;
  const doc = root.ownerDocument!;
  const walk = doc.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const piece = doc.createRange();
  const target = top + (bottom - top) / 3;
  let point: { text: Text; index: number; glyph: string; y: number } | undefined;
  for (let node: Node | null = root; node; node = walk.nextNode()) {
    if (!(node instanceof Text) || !range.intersectsNode(node)) continue;
    const start = node === range.startContainer ? range.startOffset : 0;
    const end = node === range.endContainer ? range.endOffset : node.length;
    piece.setStart(node, start);
    piece.setEnd(node, end);
    if (!Array.from(piece.getClientRects()).some(r => r.width && r.bottom > top && r.top < bottom)) continue;
    // Sample long unbroken words as well as ordinary word starts.
    for (const match of node.data.slice(start, end).matchAll(/\S{1,12}/gu)) {
      const index = start + match.index;
      const glyph = String.fromCodePoint(match[0].codePointAt(0)!);
      piece.setStart(node, index);
      piece.setEnd(node, index + glyph.length);
      const rect = piece.getClientRects()[0];
      if (!rect?.width || rect.bottom <= top || rect.top >= bottom) continue;
      if (!point || Math.abs(rect.top - target) < Math.abs(point.y - target)) point = { text: node, index, glyph, y: rect.top };
    }
  }
  if (!point) return;
  const { text, index, glyph, y } = point;
  // Selection.toString includes rendered line breaks between records. A DOM
  // Range string contains the original text nodes, without those separators.
  const prefix = range.cloneRange();
  prefix.setEnd(text, index);
  const preceding = prefix.toString().replace(/\s/g, '');
  if (!words.replace(/\s/g, '').startsWith(preceding + glyph)) return;
  let remaining = preceding.length;
  let offset = 0;
  while (offset < words.length && (remaining || /\s/.test(words[offset]))) {
    if (!/\s/.test(words[offset])) remaining--;
    offset++;
  }
  return (current: Range) => {
    const original = text.isConnected && index < text.length && current.isPointInRange(text, index);
    const node = original ? text : current.startContainer;
    const at = original ? index : offset;
    if (!(node instanceof Text) || (!original && node.data !== words) || !node.data.startsWith(glyph, at)) return;
    piece.setStart(node, at);
    piece.setEnd(node, at + glyph.length);
    const rect = piece.getClientRects()[0];
    if (rect?.width) return rect.top - y;
  };
}
