/** An occurrence in one immutable, line-normalized page. Offsets count
 * Unicode scalars, matching the native narrative reader. */
export type NarrativePassage = {
  fileVersionId: string;
  contentDigest: string;
  pageOffset: number;
  start: number;
  end: number;
  selectedText: string;
};

type NarrativeSource = {
  fileVersionId: string;
  contentDigest: string;
  offset: number;
  text: string;
};

function splitsCharacter(value: string, index: number) {
  return index > 0 && index < value.length &&
    /[\uD800-\uDBFF]/.test(value[index - 1]) && /[\uDC00-\uDFFF]/.test(value[index]);
}

/** A textarea selection uses UTF-16 indices. A narrower selection must stay
 * inside its original occurrence even when the same words appear earlier. */
export function chooseNarrativePassage(page: NarrativeSource, previous: NarrativePassage | null,
  field: string, first: number, last: number): NarrativePassage | null {
  if (!Number.isSafeInteger(page.offset) || page.offset < 0 ||
    !Number.isInteger(first) || !Number.isInteger(last) || first < 0 || last > field.length || last <= first ||
    splitsCharacter(field, first) || splitsCharacter(field, last)) return null;
  const source = [...page.text];
  if (source.length > 2400 || !Number.isSafeInteger(page.offset + source.length)) return null;
  if (previous && (previous.fileVersionId !== page.fileVersionId || previous.contentDigest !== page.contentDigest ||
    previous.pageOffset !== page.offset || !Number.isInteger(previous.start) || !Number.isInteger(previous.end) ||
    previous.start < 0 || previous.end > source.length || previous.end <= previous.start ||
    source.slice(previous.start, previous.end).join('') !== previous.selectedText)) return null;
  if (field !== (previous?.selectedText ?? page.text)) return null;
  const selectedText = field.slice(first, last);
  if (!selectedText.trim() || /[\u0000-\u0009\u000b-\u001f\u007f-\u009f\ud800-\udfff]/u.test(selectedText) ||
    [...selectedText].some(character => (character.codePointAt(0)! & 0xffff) >= 0xfffe)) return null;
  const start = (previous?.start ?? 0) + [...field.slice(0, first)].length;
  return {
    fileVersionId: page.fileVersionId, contentDigest: page.contentDigest, pageOffset: page.offset,
    start, end: start + [...selectedText].length, selectedText,
  };
}
