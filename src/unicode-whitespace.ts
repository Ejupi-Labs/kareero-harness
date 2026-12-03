// Unicode White_Space characters and the optional byte order mark are single UTF-16 code units.
export function trimUnicodeWhitespace(text: string, byteOrderMark: 'preserve-bom' | 'trim-bom' = 'preserve-bom'): string {
  const whitespace = byteOrderMark === 'trim-bom' ? /[\p{White_Space}\uFEFF]/u : /\p{White_Space}/u;
  let start = 0;
  let end = text.length;
  while (start < end && whitespace.test(text[start])) start++;
  while (end > start && whitespace.test(text[end - 1])) end--;
  return text.slice(start, end);
}
