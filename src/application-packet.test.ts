// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApplicationPacket } from './application-packet';
import { packetAdapter, type PacketDraft, type Reviewed, type Saved } from './local-packets';
const scope = { goalId: '123e4567-e89b-42d3-a456-426614174000', vacancyId: 'kept-water-role' };
const when = '2026-12-01T10:20:30.000Z';
const selection = { ...scope, postingIndex: null, revision: 'a'.repeat(64) };
const source = {
  ...scope,
  goalTitle: 'Environmental work',
  listingId: 'listing-12',
  listingTitle: 'Water quality internship',
  provider: 'Panta',
  postingIndex: null,
  source: null,
  observedAt: when,
  lastCheckedAt: when,
  referenceState: 'observed',
  advertisedType: null,
};
const fact = {
  id: '123e4567-e89b-42d3-a456-426614174001',
  revision: '123e4567-e89b-42d3-a456-426614174002',
  kind: 'project' as const,
  contribution: 'Mapped three river basins.',
  source: 'Private notebook',
  confirmedAt: when,
};
const operation = { ...scope, operationId: '123e4567-e89b-42d3-a456-426614174003', digest: 'b'.repeat(64) };
const ctx = { postings: [{ selection, source }], facts: [fact], history: [] };
const wait = () => new Promise((resolve) => setTimeout(resolve, 0));
afterEach(() => {
  localStorage.clear();
  document.body.replaceChildren();
});
function setup() {
  let reviewed: Reviewed, result: Saved | undefined;
  const calls = vi.fn(async (command: string, args: Record<string, unknown>) => {
    switch (command) {
      case 'get_packet_context':
        return structuredClone(ctx);
      case 'preview_application_packet': {
        const draft = args.input as PacketDraft;
        reviewed = {
          draft,
          source,
          reviewedAt: when,
          facts: draft.facts.length ? [fact] : [],
          documents: {
            cv: draft.facts.map((f) => ({ style: 'body', text: f.cv })),
            letter: [{ style: 'body', text: draft.narrative }],
          },
        };
        const qs =
          draft.narrativeApproved && draft.facts.every((f) => f.wordingApproved) && draft.facts.length
            ? []
            : ['Which confirmed contribution and motivation should be included?'];
        return { reviewed, operation: qs.length ? null : operation, questions: qs };
      }
      case 'save_application_packet':
        result = { reviewed, version: 1, savedAt: when, operation };
        throw new Error('Acknowledgment unavailable');
      case 'check_application_packet_save':
        return result ?? null;
      case 'get_application_packet':
        return result ?? null;
      case 'export_application_packet':
        return { cv: 'local/CV.docx', letter: 'local/Cover letter.docx' };
      default:
        throw Error('Unexpected request');
    }
  });
  const doc = document.createElement('main');
  document.body.append(doc);
  const mount = () => mountApplicationPacket(doc, scope, () => {}, packetAdapter(calls));
  const click = async (label: string) => {
    const b = [...doc.querySelectorAll('button')].find((v) => v.textContent === label);
    expect(b).toBeDefined();
    b!.click();
    await wait();
  };
  function field(label: string) {
    const l = [...doc.querySelectorAll('label')].find((v) => v.textContent === label);
    const input = l?.control;
    expect(input instanceof HTMLInputElement || input instanceof HTMLTextAreaElement).toBe(true);
    return input as HTMLInputElement;
  }
  function fill(label: string, v: string) {
    const input = field(label);
    input.value = v;
    input.dispatchEvent(new Event('input', { bubbles: true }));
  }
  return { mount, doc, click, field, fill, calls };
}
it('reviews the selected evidence, clears approval after edits, and reconciles the same save after reopening', async () => {
  const f = setup();
  const first = f.mount();
  await wait();
  await f.click('Review CV and cover letter');
  expect(f.doc.textContent).toContain('Which confirmed contribution');
  f.field('Include ' + fact.contribution).click();
  f.fill('Why are you applying?', 'First draft');
  f.field('I approve this motivation for the letter').click();
  f.fill('Why are you applying?', 'I want to work with stream monitoring data.');
  expect(f.field('I approve this motivation for the letter').checked).toBe(false);
  f.field('I approve this motivation for the letter').click();
  f.fill('CV wording', 'Mapped three basins.');
  f.field('I confirm my revised wording matches this fact').click();
  await f.click('Review CV and cover letter');
  expect(f.doc.textContent).toContain('Mapped three basins.');
  expect(f.calls.mock.calls.some((c) => c[0] === 'save_application_packet')).toBe(false);
  await f.click('Save reviewed version');
  expect(f.doc.textContent).toContain('could not confirm');
  first.dispose();
  f.mount();
  await wait();
  await f.click('Check this save');
  expect(f.doc.textContent).toContain('Version 1');
  expect(f.calls.mock.calls.filter((c) => c[0] === 'save_application_packet')).toHaveLength(1);
  expect(f.calls.mock.calls.find((c) => c[0] === 'check_application_packet_save')?.[1].input).toEqual(
    operation,
  );
  expect(f.calls.mock.calls.some((c) => c[0] === 'export_application_packet')).toBe(false);
  await f.click('Export Word documents');
  expect(f.doc.textContent).toContain('local/CV.docx');
  await f.click('Revise this version');
  expect(f.field('CV wording').value).toBe('Mapped three basins.');
});
it('refuses another goal or listing in a returned native context', async () => {
  const wrong = { ...ctx, postings: [{ selection, source: { ...source, goalId: 'another' } }] };
  await expect(packetAdapter(async () => wrong).context(scope)).rejects.toThrow();
});

it.each([
  { field: 'CV wording', text: 'Mapped three river basins for the notebook.', approval: 'I confirm my revised wording matches this fact' },
  { field: 'Why are you applying?', text: 'I want to learn how teams collect and compare stream readings.', approval: 'I approve this motivation for the letter' },
])('keeps new Panta $field text and approval when an earlier review finishes', async ({ field, text, approval }) => {
  const f = setup();
  const mounted = f.mount();
  let release!: () => void;
  const held = new Promise<void>(resolve => { release = resolve; });
  try {
    await wait();
    f.field('Include ' + fact.contribution).click();
    f.fill('CV wording', 'Mapped three basins.');
    f.field('I confirm my revised wording matches this fact').click();
    f.fill('Why are you applying?', 'I want to work with stream monitoring data.');
    f.field('I approve this motivation for the letter').click();
    const firstDraft: PacketDraft = {
      selection, baseVersion: 0, name: '', contact: '', narrative: 'I want to work with stream monitoring data.', narrativeApproved: true,
      facts: [{ id: fact.id, revision: fact.revision, cv: 'Mapped three basins.', letter: fact.contribution, wordingApproved: true }],
    };
    f.calls.mockImplementationOnce(async (_command, args) => {
      const submitted = structuredClone(args.input as PacketDraft);
      await held;
      const reviewed: Reviewed = { draft: submitted, source, facts: [fact], reviewedAt: when,
        documents: { cv: [{ style: 'body', text: submitted.facts[0].cv }], letter: [{ style: 'body', text: submitted.narrative }] } };
      const earlierOperation = { ...operation, operationId: '123e4567-e89b-42d3-a456-426614174004', digest: 'c'.repeat(64) };
      return { operation: earlierOperation, questions: [], reviewed };
    });
    await f.click('Review CV and cover letter');
    expect(f.calls.mock.calls.at(-1)).toEqual(['preview_application_packet', { input: firstDraft }]);
    expect(f.doc.getAttribute('aria-busy')).toBe('true');
    expect(f.field(field).disabled).toBe(false);
    f.field(field).focus();
    f.fill(field, text);
    expect(f.field(approval).checked).toBe(false);
    release();
    await wait();

    expect([...f.doc.querySelectorAll('button')].some(control => control.textContent === 'Save reviewed version')).toBe(false);
    expect(f.field(field).value).toBe(text);
    expect(f.field('I confirm my revised wording matches this fact').checked).toBe(field !== 'CV wording');
    expect(f.field('I approve this motivation for the letter').checked).toBe(field !== 'Why are you applying?');
    expect(f.calls.mock.calls.filter(([command]) => command === 'save_application_packet')).toHaveLength(0);

    f.field(approval).click();
    await f.click('Review CV and cover letter');
    const revised = field === 'CV wording' ? { ...firstDraft, facts: [{ ...firstDraft.facts[0], cv: text }] }
      : { ...firstDraft, narrative: text };
    expect(f.calls.mock.calls.filter(([command]) => command === 'preview_application_packet')).toEqual([
      ['preview_application_packet', { input: firstDraft }], ['preview_application_packet', { input: revised }],
    ]);
    expect(f.doc.textContent).toContain(text);
    expect([...f.doc.querySelectorAll('button')].some(control => control.textContent === 'Save reviewed version')).toBe(true);
    expect(f.calls.mock.calls.filter(([command]) => command === 'save_application_packet')).toHaveLength(0);
  } finally {
    release();
    mounted.dispose();
  }
});

it('loads the provider context before offering a previous save or any application action', async () => {
  const key = 'application-packet-pending.' + scope.goalId + '.' + scope.vacancyId;
  localStorage.setItem(key, JSON.stringify(operation));
  const f = setup();
  f.calls.mockRejectedValueOnce(new Error('unavailable'));
  const view = f.mount();
  await wait();
  expect([...f.doc.querySelectorAll('button')].map((item) => item.textContent)).toEqual([
    'Load packet',
    'Back to listing',
  ]);
  expect(localStorage.getItem(key)).toBe(JSON.stringify(operation));
  await f.click('Load packet');
  expect(f.doc.textContent).toContain('Check this save');
  expect(f.calls.mock.calls.map(([command]) => command)).toEqual(['get_packet_context', 'get_packet_context']);
  view.dispose();
});
