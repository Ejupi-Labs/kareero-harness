// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { fixtureId as id } from './campaign-cv-draft.test-fixture';
import { savedPacketCvFixture } from './saved-campaign-packet-cv.test-fixture';
import { mountSavedPacketFixture } from './saved-packet-cv-mounted.test-fixture';

const disposals: Array<() => void> = [];
afterEach(() => {
  for (const dispose of disposals.splice(0)) dispose();
  Reflect.deleteProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__');
  document.body.replaceChildren();
});

const change = 'Checked <stock> again before closing.';
const confirmation = 'Counted stock.\n\nCounted stock.';
function editedPacket() {
  const data = savedPacketCvFixture();
  const { review, matched, packet } = data;
  Object.assign(packet.binding, { localPreparation: 'edited_cv' });
  const { draft } = review;
  const fact = draft.facts[0];
  const anchor = { factId: fact.id, factRevision: fact.revision, emittedOrdinal: 2 };
  draft.authoredWording = { version: '1', draftId: id(501), root: data.records[0].operation,
    edits: [{ anchor, text: change, confirmedSourceDigest: 'a'.repeat(64), originalTextSha256: 'b'.repeat(64) }] };
  fact.contribution = draft.request.facts[0].wording = confirmation;
  const source = draft.paragraphs[2].provenance;
  draft.paragraphs.splice(2, 1, { text: 'Counted stock.', provenance: source }, { text: change, provenance: source });
  matched.paragraphs.splice(2, 1, { style: 'body', source, equivalent: false, text: 'Counted stock.' },
    { style: 'body', source, equivalent: false, text: change });
  return data;
}

it.each([['Direct', false], ['Agent', false], ['Agent', true]] as const)(
  'reads both versions of one edited contribution from %s with inspection records %s', async (path, enabled) => {
  const data = editedPacket();
  const f = mountSavedPacketFixture(disposals, { enabled, data });
  await f.open(path);
  if (enabled) expect(f.button('Check inspection record')).toBeTruthy();
  else expect(f.button('Check inspection record')).toBeUndefined();
  expect(f.root.textContent).toContain('Local preparation only');
  expect(f.button('Review application channels')).toBeUndefined();
  expect(f.button('Use packet for Gmail review')).toBeUndefined();
  await f.press('Compare saved text');
  const words = await vi.waitFor(() => {
    const original = f.root.querySelector('.saved-cv-text');
    expect(original?.textContent).toContain(change);
    return original!;
  });
  const returnTarget = await f.press('Review sources');
  const panel = await vi.waitFor(() => {
    const sources = f.root.querySelector('[data-packet-cv-sources]');
    expect(sources).toBeTruthy();
    return sources!;
  });
  const sections = panel.querySelectorAll('section');
  expect(sections).toHaveLength(3);
  const revised = sections[1];
  expect(revised.textContent).toContain('Confirmed contribution');
  expect(revised.textContent).toContain(confirmation);
  expect(revised.textContent).toContain('Wording in this CV');
  expect(revised.textContent).toContain('Counted stock.\n' + change);
  expect(revised.querySelector('stock')).toBeNull();
  expect(sections[2].textContent!.split('Café stock.')).toHaveLength(2);
  expect(sections[2].textContent).not.toContain('Wording in this CV');
  await f.press('Back to saved CV');
  expect(document.activeElement).toBe(returnTarget);
  expect(f.root.querySelector('.saved-cv-text')).toBe(words);
  expect(f.commands().map(([name]) => name)).toEqual([
    'read_saved_campaign_packet_cv', 'compare_saved_campaign_packet_cv_text', 'read_saved_campaign_packet_cv',
  ]);
  f.prohibitWrites();
});
