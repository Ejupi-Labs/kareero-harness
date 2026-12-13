type GoalField = HTMLInputElement | HTMLTextAreaElement;
type Position = { field: GoalField; left: number; top: number };
const position = (field: GoalField): Position => ({ field, left: field.scrollLeft, top: field.scrollTop });
const displaced = ({ field, left, top }: Position) => field.scrollLeft !== left || field.scrollTop !== top;

/** A scrollbar can move without a change of focus, selection or page offset. */
export function watchPendingGoalFields(content: HTMLElement) {
  const initial = Array.from(content.querySelectorAll<GoalField>('#goal-title, #goal-aim'), position);
  const doc = content.ownerDocument;
  const view = doc.defaultView!;
  return () => {
    const changed = initial.filter(p => content.contains(p.field) && displaced(p)).map(p => position(p.field));
    if (!changed.length) return;
    const visible = changed.map(({ field }) => ({ field, box: field.getBoundingClientRect() }))
      .filter(({ box }) => box.height > 0 && box.bottom > 0 && box.top < view.innerHeight);
    const anchor = visible.find(item => item.field === doc.activeElement) ?? visible[0];
    const previousFocus = doc.activeElement;
    return () => {
      // Making a field editable can reveal its caret. A new reason above it can move its lines.
      for (const { field, left, top } of changed) {
        if (!content.contains(field)) continue;
        if (field.scrollLeft !== left) field.scrollLeft = left;
        if (field.scrollTop !== top) field.scrollTop = top;
      }
      if (anchor && content.contains(anchor.field)) {
        const shift = anchor.field.getBoundingClientRect().top - anchor.box.top;
        if (Math.abs(shift) >= 1) view.scrollTo({ top: view.scrollY + shift, behavior: 'instant' });
      }
      if (previousFocus instanceof HTMLInputElement && doc.activeElement === previousFocus &&
          !previousFocus.readOnly && previousFocus.id === 'goal-title' && anchor) {
        const fields = initial.map(({ field }) => position(field));
        return settleTitleCaret(previousFocus, anchor.field, fields, changed.some(p => p.field === previousFocus));
      }
    };
  };
}

// WebKit can reveal the old title caret between the first two paints after readOnly clears.
// Only repair a jump to that caret, never an arbitrary change to the page or a field.
function settleTitleCaret(title: HTMLInputElement, anchor: GoalField, fields: Position[], titleWasMoved: boolean) {
  const doc = title.ownerDocument;
  const view = doc.defaultView!;
  if (!view.requestAnimationFrame || title.selectionStart !== title.selectionEnd) return;
  const caret = title.selectionStart, x = title.scrollLeft, y = view.scrollY;
  const top = title.getBoundingClientRect().top;
  const style = view.getComputedStyle(title);
  const inset = (parseFloat(style.paddingTop) || 0) + (parseFloat(style.borderTopWidth) || 0);
  const line = anchor.getBoundingClientRect();
  const prior = doc.getSelection();
  const { anchorNode, anchorOffset, focusNode, focusOffset } = prior ?? {};
  // Either field can receive a new reading position before the second paint.
  const selections = fields.map(({ field }) => ({
    field, start: field.selectionStart, end: field.selectionEnd, direction: field.selectionDirection,
  }));
  function current() {
    const selection = doc.getSelection();
    return title.isConnected && anchor.isConnected && doc.activeElement === title && !title.readOnly &&
      selection?.anchorNode === anchorNode && selection?.anchorOffset === anchorOffset &&
      selection?.focusNode === focusNode && selection?.focusOffset === focusOffset &&
      selections.every(({ field, start, end, direction }) => field.isConnected && field.selectionStart === start &&
        field.selectionEnd === end && field.selectionDirection === direction);
  }

  const activity = new AbortController();
  const stop = () => { activity.abort(); view.cancelAnimationFrame(frame); };
  for (const type of ['keydown', 'beforeinput', 'input', 'pointerdown', 'touchstart', 'wheel', 'focusin', 'blur', 'resize']) {
    view.addEventListener(type, stop, { capture: true, passive: true, signal: activity.signal });
  }
  let frame = view.requestAnimationFrame(() => {
    if (!current() || view.scrollY !== y || fields.some(displaced)) return stop();
    frame = view.requestAnimationFrame(() => {
      stop();
      if (!current() || fields.some(p => p.field === title
        ? p.field.scrollTop !== p.top : displaced(p))) return;
      const after = anchor.getBoundingClientRect();
      const pageShift = y - view.scrollY;
      if (line.width !== after.width || line.height !== after.height ||
          Math.abs(after.top - line.top - pageShift) > 1) return;
      const movedToCaret = top + inset < 0 && pageShift > 0 &&
        Math.abs(title.getBoundingClientRect().top + inset) <= 2;
      if (pageShift && !movedToCaret) return;
      if (title.scrollLeft !== x) {
        if (!titleWasMoved) return;
        const edge = caret === 0 ? 0 : caret === title.value.length ? title.scrollWidth - title.clientWidth : null;
        if (edge === null || Math.abs(title.scrollLeft - edge) > 1) return;
        title.scrollLeft = x;
      }
      if (movedToCaret) view.scrollTo({ top: y, behavior: 'instant' });
    });
  });
  return stop;
}
