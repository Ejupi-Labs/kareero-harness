// @vitest-environment jsdom
import { waysToApply } from './application-ways.test-fixture';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountApplicationPacket } from './application-packet';
import * as packets from './local-packets';
import type { CapturedAttachments as AttachmentReview, PacketContext, Saved } from './local-packets';
import type { CapturedPacketEntry } from './captured-packet';
import { browserAssessmentId } from './browser-listings';
import { browserVacancy, facts, goal, listing, namesake, scope, secondGoalVersion, selectedPosting, version1, version2 } from './captured-application.test-fixture';

type Caller = (command: string, args: Record<string, unknown>) => Promise<unknown>;
type AttachmentReader = (value: Saved, call?: Caller) => Promise<AttachmentReview>;
const command = 'get_captured_packet_attachments';
const exportCommand = 'export_captured_packet_attachments';
const saveBoth = 'Save both Word files';
const copyPath = 'Copy folder path';
const folder = '/home/synthetic/application-exports/packet-Ab12Cd34/Version 2';
const reviewLabel = 'Review Word attachments';
const continueLabel = 'Continue to Gmail in Agent';
const backLabel = /^Back to (?:the )?saved (?:version|packet)$/;
const settle = () => new Promise(resolve => setTimeout(resolve, 0));

// Reuse the frozen Browser application journey with a distinctive synthetic
// name and literal punctuation in its saved wording.
const saved = structuredClone(version2);
const applicant = 'Élodie Synthetic & <River>';
const motivation = 'I want to compare field notes & record <water levels> carefully.';
saved.reviewed.draft.name = applicant;
saved.reviewed.draft.narrative = motivation;
saved.reviewed.documents.cv[0].text = applicant;
saved.reviewed.documents.letter[2].text = motivation;
saved.reviewed.documents.letter.at(-2)!.text = applicant;
const valid: AttachmentReview = { packet: saved, attachments: [
  { name: 'CV.docx', bytes: 4187, sha256: 'a1'.repeat(32) },
  { name: 'Cover letter.docx', bytes: 5076, sha256: 'b2'.repeat(32) },
] };
const request = { input: { operation: saved.operation, version: saved.version } };
const row = (packet: Saved) => ({ version: packet.version, savedAt: packet.savedAt, operationId: packet.operation.operationId });
const initialContext: PacketContext = { postings: [selectedPosting], facts, history: [row(saved), row(version1)] };

function reader(): AttachmentReader {
  // The missing export should fail the behavior assertion before implementation,
  // without preventing the existing test suite from loading or type checking.
  const read = (packets as typeof packets & { readCapturedAttachments?: AttachmentReader }).readCapturedAttachments;
  expect(read, 'The passive local attachment reader').toBeTypeOf('function');
  return read!;
}

function anotherCapture(value: AttachmentReview) {
  const observation = { ...structuredClone(namesake), payload: structuredClone(listing.payload) };
  const vacancyId = browserAssessmentId(observation);
  value.packet.operation.vacancyId = vacancyId;
  value.packet.reviewed.draft.selection.vacancyId = vacancyId;
  value.packet.reviewed.source.vacancyId = vacancyId;
  value.packet.reviewed.source.browserObservation = observation;
}

const responseChanges: [string, (value: AttachmentReview) => unknown][] = [
  ['an absent response', () => null],
  ['a response with an extra field', v => ({ ...v, path: 'local/unrequested.docx' })],
  ['a response with an inherited field', v => Object.assign(Object.create({ extra: true }), v)],
  ['another capture with the same title, employer, URL and words', v => { anotherCapture(v); return v; }],
  ['another goal', v => ({ ...v, packet: structuredClone(secondGoalVersion) })],
  ['an earlier saved operation', v => ({ ...v, packet: structuredClone(version1) })],
  ['a different operation digest', v => { v.packet.operation.digest = 'e'.repeat(64); return v; }],
  ['a changed version under the same operation', v => { v.packet.version++; v.packet.reviewed.draft.baseVersion++; return v; }],
  ['a changed saved date', v => { v.packet.savedAt = version1.savedAt; return v; }],
  ['a changed evidence review date', v => { v.packet.reviewed.reviewedAt = version1.reviewed.reviewedAt; return v; }],
  ['a changed source revision', v => { v.packet.reviewed.draft.selection.revision = 'f'.repeat(64); return v; }],
  ['a changed goal title', v => { v.packet.reviewed.source.goalTitle = 'Other synthetic goal'; return v; }],
  ['changed capture words under the same receipt', v => { v.packet.reviewed.source.browserObservation!.payload.excerpt = 'Changed observation.'; return v; }],
  ['a changed observed employer', v => { v.packet.reviewed.source.browserObservation!.payload.employer = 'Other synthetic employer'; return v; }],
  ['changed confirmed fact content under the same revision', v => { v.packet.reviewed.facts[0].contribution = 'Different factual claim.'; return v; }],
  ['another fact revision in the source and draft', v => { v.packet.reviewed.facts[0].revision = facts[2].revision; v.packet.reviewed.draft.facts[0].revision = facts[2].revision; return v; }],
  ['a different fact order', v => { v.packet.reviewed.facts.reverse(); v.packet.reviewed.draft.facts.reverse(); return v; }],
  ['changed approved CV wording', v => { v.packet.reviewed.draft.facts[0].cv = 'Other CV wording.'; return v; }],
  ['changed motivation', v => { v.packet.reviewed.draft.narrative = 'Other motivation.'; return v; }],
  ['changed approval', v => { v.packet.reviewed.draft.narrativeApproved = false; return v; }],
  ['changed frozen CV text', v => { v.packet.reviewed.documents.cv[0].text = 'Other CV title'; return v; }],
  ['changed frozen letter text', v => { v.packet.reviewed.documents.letter[2].text = 'Other letter words.'; return v; }],
  ['extra saved review data', v => { Object.assign(v.packet.reviewed, { path: '/unexpected' }); return v; }],
  ['an extra paragraph property', v => { Object.assign(v.packet.reviewed.documents.cv[0], { html: '<b>Replacement</b>' }); return v; }],
  ['no attachments', v => ({ ...v, attachments: [] })],
  ['one attachment', v => ({ ...v, attachments: [v.attachments[0]] })],
  ['an extra attachment', v => ({ ...v, attachments: [...v.attachments, v.attachments[0]] })],
  ['reversed attachments', v => { v.attachments.reverse(); return v; }],
  ['a duplicated attachment name', v => { v.attachments[1].name = v.attachments[0].name; return v; }],
  ['a different CV filename', v => { v.attachments[0].name = 'CV variant.docx'; return v; }],
  ['a path in the letter filename', v => { v.attachments[1].name = 'folder/Cover letter.docx'; return v; }],
  ['empty bytes', v => { v.attachments[0].bytes = 0; return v; }],
  ['negative bytes', v => { v.attachments[1].bytes = -4; return v; }],
  ['fractional bytes', v => { v.attachments[0].bytes = 2.5; return v; }],
  ['an unsafe byte count', v => { v.attachments[1].bytes = Number.MAX_SAFE_INTEGER + 1; return v; }],
  ['a byte count encoded as text', v => { Object.assign(v.attachments[0], { bytes: '4187' }); return v; }],
  ['an uppercase SHA-256', v => { v.attachments[0].sha256 = 'A1'.repeat(32); return v; }],
  ['a truncated SHA-256', v => { v.attachments[1].sha256 = 'b2'.repeat(31); return v; }],
  ['a nonhex SHA-256', v => { v.attachments[0].sha256 = 'z'.repeat(64); return v; }],
  ['extra attachment data', v => { Object.assign(v.attachments[1], { path: '/unexpected' }); return v; }],
];

describe('reading the exact saved Browser Word attachments', () => {
  it('uses only the complete operation and version, and returns both ordered receipts with the frozen packet', async () => {
    const invoke = vi.fn<Caller>(async () => structuredClone(valid));
    const read = reader();
    await expect(read(saved, invoke)).resolves.toEqual(valid);
    expect(invoke).toHaveBeenCalledExactlyOnceWith(command, request);
  });

  it.each(responseChanges)('refuses %s', async (_label, damage) => {
    const invoke = vi.fn<Caller>(async () => damage(structuredClone(valid)));
    const read = reader();
    await expect(read(saved, invoke)).rejects.toThrow();
    expect(invoke).toHaveBeenCalledExactlyOnceWith(command, request);
  });
});

const lives = new Set<() => void>();
afterEach(() => {
  for (const dispose of lives) dispose();
  lives.clear(); document.getSelection()?.removeAllRanges(); localStorage.clear(); document.body.replaceChildren();
});

function fixture(origin: 'goal' | 'agent', withContinuation = true) {
  const host = document.body.appendChild(document.createElement('main'));
  const continuation = vi.fn<(review: AttachmentReview, stillHere: () => boolean, opener: HTMLButtonElement) => void>();
  const use = vi.fn<(value: Saved) => void>();
  const back = vi.fn();
  const entry: CapturedPacketEntry = origin === 'goal' ? { origin, listing } : { origin, vacancy: browserVacancy,
    packet: { vacancyId: scope.vacancyId, operationId: version1.operation.operationId, version: version1.version,
      facts: version1.reviewed.facts.map(({ id, revision }) => ({ id, revision })) } };
  let context = () => structuredClone(initialContext);
  let exported: () => unknown = () => ({ ...request.input, attachments: structuredClone(valid.attachments), folder });
  let response: () => unknown = () => structuredClone(valid);
  let versionRead = (packet: Saved): unknown => structuredClone(packet);
  const calls = vi.fn<Caller>(async (name, args) => {
    if (name === 'get_packet_context') { expect(args).toEqual({ input: scope }); return context(); }
    if (name === 'get_application_packet') {
      const packet = [saved, version1].find(item => (args.input as { operationId: string }).operationId === item.operation.operationId);
      expect(args).toEqual({ input: { ...scope, operationId: packet!.operation.operationId } });
      return versionRead(packet!);
    }
    if (name === exportCommand) return exported();
    if (name === command) { expect(args).toEqual(request); return response(); }
    if (name === 'export_application_packet') return { cv: 'local/Frozen CV.docx', letter: 'local/Frozen cover letter.docx' };
    if (name === 'describe_application_ways') return waysToApply();
    throw new Error('Unexpected request: ' + name);
  });
  let visit: ReturnType<typeof mountApplicationPacket>;
  function dispose() { visit.dispose(); lives.delete(dispose); }
  function mount(resume?: Saved) {
    const review = resume && { packet: resume, attachments: structuredClone(valid.attachments) };
    visit = mountApplicationPacket(host, scope, () => { back(); dispose(); }, packets.packetAdapter(calls),
      origin === 'agent' ? use : undefined, entry, withContinuation ? continuation : undefined, review);
    lives.add(dispose);
  }
  function button(label: string | RegExp) {
    return [...host.querySelectorAll<HTMLButtonElement>('button')].find(item => typeof label === 'string'
      ? item.textContent === label : label.test(item.textContent ?? ''));
  }
  async function press(label: string | RegExp) {
    const control = button(label);
    expect(control, String(label)).toBeDefined();
    expect(control!.disabled).toBe(false);
    expect(control!.getAttribute('aria-disabled')).not.toBe('true');
    control!.focus(); control!.click(); await settle();
  }
  const openVersion = (n: number) => press(new RegExp(`^Open saved version ${n}(?:\\s|$)`));
  const available = (label: string) => {
    const control = button(label);
    return !!control && !control.disabled && control.getAttribute('aria-disabled') !== 'true';
  };
  const inputs = (name: string) => calls.mock.calls.filter(([command]) => command === name).map(([, args]) => args);
  return { host, calls, continuation, use, back, mount, dispose, button, press, openVersion, available, inputs,
    context: (value: PacketContext) => { context = () => structuredClone(value); }, response: (value: () => unknown) => { response = value; },
    exported: (value: () => unknown) => { exported = value; },
    versionRead: (value: typeof versionRead) => { versionRead = value; } };
}

function noHandoff(f: ReturnType<typeof fixture>) {
  expect(f.use).not.toHaveBeenCalled();
  expect(f.continuation).not.toHaveBeenCalled();
  expect(f.inputs('export_application_packet')).toEqual([]);
  expect(f.calls.mock.calls.every(([name]) => ['get_packet_context', 'get_application_packet', 'describe_application_ways', command].includes(name))).toBe(true);
}
function assertSavedIdentity(host: HTMLElement) {
  for (const value of [goal.title, listing.payload.title, listing.payload.employer!, listing.commitReceiptId, saved.savedAt,
    saved.operation.operationId, applicant, motivation]) expect(host.textContent).toContain(value);
}
function attachmentSection(host: HTMLElement, name: string) {
  const heading = [...host.querySelectorAll('h2,h3,h4,h5')].find(node => node.textContent?.trim().startsWith(name));
  expect(heading, name).toBeDefined();
  const section = heading!.closest('section,article');
  expect(section).not.toBeNull();
  return section!;
}
function assertComparison(host: HTMLElement) {
  assertSavedIdentity(host);
  for (const [index, attachment] of valid.attachments.entries()) {
    const section = attachmentSection(host, attachment.name);
    expect(section.textContent?.replace(/[ ,\u00a0\u202f]/g, '')).toContain(attachment.bytes + 'bytes');
    const paragraphs = index === 0 ? saved.reviewed.documents.cv : saved.reviewed.documents.letter;
    for (const paragraph of paragraphs) expect(section.textContent).toContain(paragraph.text);
    if (index === 0) expect(section.textContent).not.toContain(motivation);
  }
  expect(host.textContent).toMatch(/page layout (?:has not been|was not) inspected/i);
  expect(host.textContent).toMatch(/previously exported copy may differ/i);
  for (const attachment of valid.attachments) {
    const disclosure = [...host.querySelectorAll<HTMLDetailsElement>('details')].find(item => item.textContent?.includes(attachment.sha256));
    expect(disclosure, 'Digest available on demand').toBeDefined();
    expect(disclosure!.open).toBe(false);
  }
  for (const disclosure of [...host.querySelectorAll<HTMLDetailsElement>('details')].filter(item =>
    valid.attachments.some(attachment => item.textContent?.includes(attachment.sha256)))) {
    const summary = disclosure.querySelector('summary')!;
    expect(summary.textContent).toMatch(/sha-256|digest/i);
    summary.click();
    expect(disclosure.open).toBe(true);
  }
}

describe('Review Word attachments from the saved Browser version', () => {
  it.each(['goal', 'agent'] as const)('compares and returns from the exact current saved packet in %s, then passes one deliberate intent', async origin => {
    const f = fixture(origin); f.mount(); await settle();
    expect(f.button(reviewLabel)).toBeUndefined();
    await f.openVersion(2);
    expect(f.button('Revise this version')).toBeDefined();
    expect(f.button('Export Word documents')).toBeDefined();
    expect(f.button(reviewLabel)).toBeDefined();
    expect(f.button(origin === 'goal' ? /review.*test portal/i : 'Use this version in agent session')).toBeDefined();
    expect(f.button(continueLabel)).toBeUndefined();
    noHandoff(f);
    await f.press(reviewLabel);
    expect(f.inputs(command)).toEqual([request]);
    assertComparison(f.host);
    noHandoff(f);
    await f.press(backLabel);
    expect(document.activeElement).toBe(f.button(reviewLabel));
    expect(f.button(continueLabel)).toBeUndefined();
    expect(f.back).not.toHaveBeenCalled();
    await f.press(reviewLabel);
    expect(f.inputs(command)).toEqual([request, request]);
    const opener = f.button(continueLabel);
    await f.press(continueLabel);
    expect(f.continuation).toHaveBeenCalledExactlyOnceWith(valid, expect.any(Function), opener);
    expect(f.continuation.mock.calls[0][2]).toBe(opener);
    expect(f.continuation.mock.calls[0][1]?.()).toBe(true);
    expect(f.use).not.toHaveBeenCalled();
    expect(f.calls.mock.calls.map(([name]) => name)).toEqual(['get_packet_context', 'get_application_packet', 'describe_application_ways', command, command]);
  });

  it('keeps the local review usable without a continuation handler', async () => {
    const f = fixture('goal', false); f.mount(); await settle(); await f.openVersion(2);
    await f.press(reviewLabel);
    assertComparison(f.host);
    expect(f.button(continueLabel)).toBeUndefined();
    await f.press(backLabel);
    expect(document.activeElement).toBe(f.button(reviewLabel));
    noHandoff(f);
  });

  it('does not put a held Enter on the separate Gmail continuation', async () => {
    const f = fixture('agent'); f.mount(); await settle(); await f.openVersion(2);
    const review = f.button(reviewLabel);
    expect(review).toBeDefined();
    review!.focus();
    review!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true }));
    review!.click(); await settle();
    expect(f.available(continueLabel)).toBe(true);
    expect(document.activeElement).not.toBe(f.button(continueLabel));
    document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', repeat: true, bubbles: true }));
    document.activeElement?.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true }));
    expect(f.inputs(command)).toEqual([request]);
    noHandoff(f);
    const opener = f.button(continueLabel);
    await f.press(continueLabel);
    expect(f.continuation).toHaveBeenCalledExactlyOnceWith(valid, expect.any(Function), opener);
    expect(f.continuation.mock.calls[0][2]).toBe(opener);
  });

  it('withdraws a delayed parent continuation when the comparison is left, even after reopening the exact same version', async () => {
    const f = fixture('goal'); f.mount(); await settle(); await f.openVersion(2); await f.press(reviewLabel);
    await f.press(continueLabel);
    const firstGuard = f.continuation.mock.calls[0][1]!;
    expect(firstGuard()).toBe(true);
    await f.press(backLabel);
    expect(firstGuard()).toBe(false);
    await f.press(reviewLabel); await f.press(continueLabel);
    const secondGuard = f.continuation.mock.calls[1][1]!;
    expect(firstGuard()).toBe(false);
    expect(secondGuard()).toBe(true);
    await f.press('Back to listing');
    expect(secondGuard()).toBe(false);
    expect(f.inputs(command)).toEqual([request, request]);
    expect(f.use).not.toHaveBeenCalled();
  });

  it('keeps the ordinary Panta packet actions and does not request Browser attachments', async () => {
    const pantaScope = { goalId: goal.id, vacancyId: 'synthetic-retained-panta' };
    const panta = structuredClone(saved);
    Object.assign(panta.operation, pantaScope);
    Object.assign(panta.reviewed.draft.selection, pantaScope);
    Object.assign(panta.reviewed.source, pantaScope, { provider: 'Panta', lastCheckedAt: listing.payload.observedAt, referenceState: 'observed' });
    delete panta.reviewed.source.browserObservation;
    const native = vi.fn<Caller>(async name => {
      if (name === 'get_packet_context') return { postings: [{ selection: panta.reviewed.draft.selection, source: panta.reviewed.source }], facts, history: [row(panta)] };
      if (name === 'get_application_packet') return panta;
      throw new Error('Unexpected non-Browser command: ' + name);
    });
    const host = document.body.appendChild(document.createElement('main'));
    const use = vi.fn(), continueTo = vi.fn();
    const mounted = mountApplicationPacket(host, pantaScope, vi.fn(), packets.packetAdapter(native), use, undefined, continueTo);
    lives.add(mounted.dispose); await settle();
    const versionButton = [...host.querySelectorAll('button')].find(item => item.textContent?.startsWith('Open version 2'))!;
    expect(versionButton).toBeDefined(); versionButton.focus(); versionButton.click(); await settle();
    const labels = [...host.querySelectorAll('button')].map(item => item.textContent);
    expect(labels).toContain('Use this version in agent session');
    expect(labels).toContain('Revise this version');
    expect(labels).toContain('Export Word documents');
    expect(labels).not.toContain(reviewLabel);
    expect(labels).not.toContain(continueLabel);
    expect(native.mock.calls.map(([name]) => name)).toEqual(['get_packet_context', 'get_application_packet', 'describe_application_ways']);
    expect(use).not.toHaveBeenCalled();
    expect(continueTo).not.toHaveBeenCalled();
  });

  it.each(['earlier version', 'changed fact revision', 'pending save'] as const)('withholds attachment review and continuation for a %s', async state => {
    const f = fixture('agent');
    if (state === 'changed fact revision') {
      const updated = structuredClone(initialContext);
      updated.facts[1].revision = facts[2].revision;
      f.context(updated);
    }
    if (state === 'pending save') localStorage.setItem(`application-packet-pending.${scope.goalId}.${scope.vacancyId}`, JSON.stringify(saved.operation));
    f.mount(); await settle();
    if (state === 'pending save') expect(f.button('Check this save')).toBeDefined();
    else {
      await f.openVersion(state === 'earlier version' ? 1 : 2);
      expect(f.button('Revise this version')).toBeDefined();
      expect(f.button('Export Word documents')).toBeDefined();
    }
    expect(f.available(reviewLabel)).toBe(false);
    expect(f.available(continueLabel)).toBe(false);
    expect(f.inputs(command)).toEqual([]);
    noHandoff(f);
    if (state === 'earlier version') {
      await f.press('Export Word documents');
      expect(f.inputs('export_application_packet')).toEqual([{ input: { ...scope, operationId: version1.operation.operationId } }]);
      expect(f.available(continueLabel)).toBe(false);
      expect(f.continuation).not.toHaveBeenCalled();
    }
  });

  it.each([
    ['a refused read', () => { throw { code: 'stale_evidence' }; }],
    ['a contradictory pair', () => ({ ...structuredClone(valid), attachments: [...valid.attachments].reverse() })],
  ] as const)('keeps the current saved view on %s and permits a deliberate retry', async (_label, answer) => {
    const f = fixture('goal'); f.mount(); await settle(); await f.openVersion(2);
    f.response(answer);
    await f.press(reviewLabel);
    expect(f.available(continueLabel)).toBe(false);
    expect(f.host.textContent).toContain(motivation);
    expect(f.host.querySelector('[role=status]')?.textContent?.trim()).toBeTruthy();
    expect(f.button('Revise this version')).toBeDefined();
    expect(f.button('Back to listing')).toBeDefined();
    noHandoff(f);
    f.response(() => structuredClone(valid));
    await f.press(reviewLabel);
    expect(f.available(continueLabel)).toBe(true);
    expect(f.inputs(command)).toEqual([request, request]);
    noHandoff(f);
  });

  it.each(['bytes', 'sha256'] as const)('refuses a changed %s on a later read of the same frozen operation', async field => {
    const f = fixture('agent'); f.mount(); await settle(); await f.openVersion(2); await f.press(reviewLabel); await f.press(backLabel);
    const changed = structuredClone(valid);
    if (field === 'bytes') changed.attachments[1].bytes++;
    else changed.attachments[1].sha256 = 'c3'.repeat(32);
    f.response(() => changed);
    await f.press(reviewLabel);
    expect(f.available(continueLabel)).toBe(false);
    expect(f.host.textContent).toContain(motivation);
    expect(f.host.querySelector('[role=status]')?.textContent?.trim()).toBeTruthy();
    expect(f.inputs(command)).toEqual([request, request]);
    noHandoff(f);
  });

  it.each(['success', 'failure'] as const)('leaves later focus and selected wording in place on delayed %s', async outcome => {
    const f = fixture('goal'); f.mount(); await settle(); await f.openVersion(2);
    let resolve!: (value: unknown) => void, reject!: (error: unknown) => void;
    const delayed = new Promise((ok, no) => { resolve = ok; reject = no; });
    f.response(() => delayed);
    await f.press(reviewLabel);
    expect(f.host.getAttribute('aria-busy')).toBe('true');
    const later = f.button('Export Word documents')!;
    later.focus();
    const words = [...f.host.querySelectorAll('p')].find(item => item.textContent === motivation)!;
    const range = document.createRange(); range.selectNodeContents(words);
    document.getSelection()!.removeAllRanges();
    document.getSelection()!.addRange(range);
    document.dispatchEvent(new Event('selectionchange'));
    if (outcome === 'success') resolve(structuredClone(valid));
    else reject(new Error('Unavailable'));
    await settle();
    expect(document.activeElement).toBe(later);
    expect(words.isConnected).toBe(true);
    expect(document.getSelection()?.toString()).toBe(motivation);
    expect(f.available(continueLabel)).toBe(false);
    noHandoff(f);
    document.getSelection()!.removeAllRanges();
    f.response(() => structuredClone(valid));
    await f.press(reviewLabel);
    expect(f.available(continueLabel)).toBe(true);
    expect(f.inputs(command)).toEqual([request, request]);
    noHandoff(f);
  });

  it('retires the abandoned comparison even when an identical saved packet is reopened', async () => {
    const f = fixture('agent'); f.mount(); await settle(); await f.openVersion(2);
    let release!: (value: unknown) => void;
    f.response(() => new Promise(resolve => { release = resolve; }));
    await f.press(reviewLabel);
    await f.press('Back to listing');
    expect(f.back).toHaveBeenCalledTimes(1);
    f.mount(); await settle(); await f.openVersion(2);
    const currentAction = f.button(reviewLabel);
    currentAction!.focus();
    release(structuredClone(valid)); await settle();
    expect(document.activeElement).toBe(currentAction);
    expect(f.button(reviewLabel)).toBe(currentAction);
    expect(f.available(continueLabel)).toBe(false);
    noHandoff(f);
    f.response(() => structuredClone(valid));
    await f.press(reviewLabel);
    expect(f.available(continueLabel)).toBe(true);
    noHandoff(f);
  });
});

describe('returning to the exact saved Browser documents after the local comparison', () => {
  const getVersion = (packet: Saved) => ({ input: { ...scope, operationId: packet.operation.operationId } });

  it.each(['goal', 'agent'] as const)('reads the exact earlier version on a new %s visit without silently choosing current work', async origin => {
    const f = fixture(origin); f.mount(version1); await settle();
    expect(f.inputs('get_packet_context')).toEqual([{ input: scope }]);
    expect(f.inputs('get_application_packet')).toEqual([getVersion(version1)]);
    expect(f.host.textContent).toContain(version1.reviewed.draft.narrative);
    expect(f.host.textContent).not.toContain(motivation);
    expect(f.button('Revise this version')).toBeDefined();
    expect(f.button('Export Word documents')).toBeDefined();
    expect(f.available(reviewLabel)).toBe(false);
    expect(f.available(continueLabel)).toBe(false);
    expect(f.button(/^Open saved version 2/)).toBeDefined();
    noHandoff(f);
  });

  it('re-reads the exact current saved version before offering a fresh local attachment review', async () => {
    const f = fixture('goal'); f.mount(saved); await settle();
    expect(f.inputs('get_application_packet')).toEqual([getVersion(saved)]);
    expect(f.host.textContent).toContain(motivation);
    expect(f.available(reviewLabel)).toBe(true);
    expect(f.available(continueLabel)).toBe(false);
    noHandoff(f);
    await f.press(reviewLabel);
    expect(f.inputs(command)).toEqual([request]);
    noHandoff(f);
  });

  it.each(['missing history', 'missing version', 'changed saved wording', 'other goal'] as const)('preserves usable history when returning to %s', async reason => {
    const f = fixture('agent');
    if (reason === 'missing history') f.context({ ...initialContext, history: [row(saved)] });
    if (reason === 'missing version') f.versionRead(() => null);
    if (reason === 'changed saved wording') f.versionRead(packet => {
      const changed = structuredClone(packet); changed.reviewed.documents.letter[2].text = 'Changed words.'; return changed;
    });
    f.mount(reason === 'other goal' ? secondGoalVersion : version1); await settle();
    expect(f.inputs('get_application_packet')).toEqual(reason === 'missing history' || reason === 'other goal' ? [] : [getVersion(version1)]);
    expect(f.button(/^Open saved version 2/)).toBeDefined();
    expect(f.button('Start a new version')).toBeDefined();
    expect(f.button('Back to listing')).toBeDefined();
    expect(f.host.textContent).not.toContain(version1.reviewed.draft.narrative);
    expect(f.host.textContent).not.toContain(motivation);
    expect(f.host.querySelector('[role=status]')?.textContent?.trim()).toBeTruthy();
    expect(f.available(continueLabel)).toBe(false);
    noHandoff(f);
  });

  it('keeps unresolved save recovery ahead of the requested return', async () => {
    const f = fixture('goal');
    localStorage.setItem(`application-packet-pending.${scope.goalId}.${scope.vacancyId}`, JSON.stringify(saved.operation));
    f.mount(version1); await settle();
    expect(f.button('Check this save')).toBeDefined();
    expect(f.inputs('get_application_packet')).toEqual([]);
    expect(f.inputs(command)).toEqual([]);
    expect(f.available(continueLabel)).toBe(false);
    noHandoff(f);
  });

  it('does not replace the history or later focus when the returned saved version is delayed', async () => {
    const f = fixture('agent');
    let release!: (value: unknown) => void;
    f.versionRead(() => new Promise(resolve => { release = resolve; }));
    f.mount(saved); await settle();
    expect(f.inputs('get_application_packet')).toEqual([getVersion(saved)]);
    const later = f.button(/^Open saved version 1/);
    expect(later).toBeDefined();
    later!.focus();
    release(structuredClone(saved)); await settle();
    expect(document.activeElement).toBe(later);
    expect(f.button(/^Open saved version 1/)).toBe(later);
    expect(f.host.textContent).not.toContain(motivation);
    expect(f.available(continueLabel)).toBe(false);
    noHandoff(f);
  });
});

describe('Save the two reviewed Word files locally', () => {
  async function opened() {
    const f = fixture('goal');
    f.mount(); await settle(); await f.openVersion(2); await f.press(reviewLabel);
    return f;
  }

  it.each(['goal', 'agent'] as const)('puts Copy and the selectable path before leaving the %s review', async origin => {
    const f = fixture(origin, origin === 'agent');
    f.mount(); await settle(); await f.openVersion(2); await f.press(reviewLabel);
    const save = f.button(saveBoth)!;
    const back = f.button(backLabel)!;
    const next = f.button(continueLabel);
    const otherChoices = next ? [next, back] : [back];
    expect(!!next).toBe(origin === 'agent');
    const order = () => [...f.host.querySelectorAll<HTMLElement>('button, a[href], textarea, input, select, summary, [tabindex]')]
      .filter(el => el.tabIndex >= 0 && !el.matches(':disabled') && !el.closest('[hidden], [inert], [aria-hidden=true]'));
    const afterSave = () => order().slice(order().indexOf(save) + 1);
    expect(order()).toContain(save);
    expect(afterSave().slice(0, otherChoices.length)).toEqual(otherChoices);
    let finish!: (value: unknown) => void;
    f.exported(() => new Promise(resolve => { finish = resolve; }));
    await f.press(saveBoth);
    expect(afterSave().slice(0, otherChoices.length)).toEqual(otherChoices);
    const longFolder = '/Local/Interviews/Research teams/' + 'Library and field notes/'.repeat(8)
      + 'application-exports/packet-Ab12Cd34/Version 2';
    finish({ ...request.input, attachments: valid.attachments, folder: longFolder });
    await settle();
    const copy = f.button(copyPath)!;
    const path = f.host.querySelector<HTMLTextAreaElement>('.packet-attachment-location textarea')!;
    expect(document.activeElement).toBe(save);
    expect(save.getAttribute('aria-disabled')).toBe('true');
    const route = [save, copy, path, ...otherChoices];
    expect(order().slice(order().indexOf(save), order().indexOf(save) + route.length)).toEqual(route);
    for (const control of route) expect(control.tabIndex).toBe(0);
    expect(path.readOnly).toBe(true);
    expect(path.value).toBe(longFolder);
    path.focus(); path.select();
    expect([path.selectionStart, path.selectionEnd]).toEqual([0, longFolder.length]);
    expect(f.inputs(exportCommand)).toHaveLength(1);
    expect(f.continuation).not.toHaveBeenCalled();
    await f.press(backLabel);
    expect(document.activeElement).toBe(f.button(reviewLabel));
    expect(f.host.textContent).not.toContain(longFolder);
  });

  function expectReceiptButtonLine(control: HTMLButtonElement) {
    const sheet = document.createElement('style');
    sheet.textContent = readFileSync(join(import.meta.dirname, 'vacancy-search.css'), 'utf8');
    document.head.append(sheet);
    try {
      const style = getComputedStyle(control);
      expect(style.display).toBe('block');
      expect(style.getPropertyValue('max-inline-size')).toBe('100%');
      expect(style.whiteSpace).toBe('normal');
    } finally {
      sheet.remove();
    }
  }

  it.each(['immediate', 'delayed'] as const)('names the literal folder group after Save with a %s response', async timing => {
    const f = await opened();
    const save = f.button(saveBoth)!;
    const review = save.closest('.packet-editor')!;
    const receiptSelector = 'section[aria-label="Word file save result"]';
    const receipt = review.querySelector(receiptSelector);
    expect(receipt).not.toBeNull();
    expect(review.querySelectorAll(receiptSelector)).toHaveLength(1);
    const status = receipt!.querySelector('[role=status]')!;
    expect(status).not.toBeNull();
    const originalControls = () => {
      expect(receipt!.firstElementChild).toBe(save);
      expectReceiptButtonLine(save);
      expect(save.nextElementSibling).toBe(status);
      expect(status.parentElement).toBe(receipt);
      expect(status.getAttribute('aria-atomic')).toBe('true');
    };
    originalControls();
    expect(receipt!.children).toHaveLength(2);
    expect(receipt!.querySelector('[role=group], textarea')).toBeNull();

    const literal = '/home/Résumé  and field notes/application-exports/packet-Ab12Cd34/Version 2';
    const result = { ...request.input, attachments: valid.attachments, folder: literal };
    if (timing === 'delayed') {
      let finish!: (value: unknown) => void;
      f.exported(() => new Promise(resolve => { finish = resolve; }));
      await f.press(saveBoth);
      expect(review.querySelector(receiptSelector)).toBe(receipt);
      expect(receipt!.querySelector('[role=status]')).toBe(status);
      originalControls();
      expect(receipt!.children).toHaveLength(2);
      expect(status.textContent).toBe('Saving the two Word files on this device…');
      expect(receipt!.querySelector('[role=group], textarea')).toBeNull();
      expect(f.button(copyPath)).toBeUndefined();
      finish(result);
      await settle();
    } else {
      f.exported(() => result);
      await f.press(saveBoth);
    }
    expect(review.querySelector(receiptSelector)).toBe(receipt);
    expect(receipt!.querySelector('[role=status]')).toBe(status);
    expect(status.textContent).toBe('Saved CV.docx and Cover letter.docx in a new local folder.');
    const copy = f.button(copyPath)!;
    const groups = receipt!.querySelectorAll('[role=group]');
    expect(groups).toHaveLength(1);
    const group = groups[0];
    const fields = receipt!.querySelectorAll<HTMLTextAreaElement>('textarea');
    expect(fields).toHaveLength(1);
    const field = fields[0];
    const [heading, path, instructions, feedback] = Array.from(group.children);
    expect(group.children).toHaveLength(4);
    expect([heading?.tagName, heading?.textContent]).toEqual(['H3', 'Folder path for this visit']);
    expect(document.getElementById(group.getAttribute('aria-labelledby')!)).toBe(heading);
    expect(field.hasAttribute('aria-labelledby')).toBe(false);
    expect(heading.childElementCount).toBe(1);
    const caption = heading.querySelector('label');
    expect(caption?.textContent).toBe(heading.textContent);
    expect(field.id).not.toBe('');
    expect(caption?.htmlFor).toBe(field.id);
    expect(caption?.control).toBe(field);
    expect(Array.from(field.labels)).toEqual([caption]);
    expect(path).toBe(field);
    expect(document.getElementById(field.getAttribute('aria-describedby')!)).toBe(instructions);
    expect(instructions?.textContent).toBe(
      'Copy this path or select it by hand, then paste it into your file manager’s location field.');
    expect(feedback?.getAttribute('role')).toBe('status');
    expect(feedback?.getAttribute('aria-atomic')).toBe('true');
    expect(feedback?.textContent).toBe('');
    originalControls();
    expect(Array.from(receipt!.children)).toEqual([save, status, copy, group]);
    expectReceiptButtonLine(copy);
    expect(field.dir).toBe('auto');
    expect(field.readOnly).toBe(true);
    expect(field.value).toBe(literal);
    expect(save.getAttribute('aria-disabled')).toBe('true');
    expect(document.activeElement).toBe(save);
    expect(f.inputs(exportCommand)).toHaveLength(1);
  });

  it('directs each visible caption to the selectable path of its own saved review', async () => {
    const first = await opened();
    const second = await opened();
    const reviews = [first, second];
    const fields: HTMLTextAreaElement[] = [];
    const clicks = [vi.fn(), vi.fn()];
    for (const [index, review] of reviews.entries()) {
      review.exported(() => ({ ...request.input, attachments: valid.attachments, folder }));
      await review.press(saveBoth);
      const field = review.host.querySelector<HTMLTextAreaElement>('.packet-attachment-location textarea')!;
      field.addEventListener('click', clicks[index]);
      fields.push(field);
    }
    expect(fields[0]).not.toBe(fields[1]);
    expect(fields[0].id).not.toBe(fields[1].id);
    for (const [index, review] of reviews.entries()) {
      const label = review.host.querySelector<HTMLLabelElement>('.packet-attachment-location label')!;
      expect(label.control).toBe(fields[index]);
      expect(document.getElementById(label.htmlFor)).toBe(fields[index]);
      label.click();
      expect(clicks[index]).toHaveBeenCalledOnce();
      expect(fields[index].value).toBe(folder);
      expect(review.inputs(exportCommand)).toHaveLength(1);
    }
    expect(clicks[0]).toHaveBeenCalledOnce();
  });

  it('keeps a later keyboard choice while the export finishes', async () => {
    const f = await opened();
    let finish!: (value: unknown) => void;
    f.exported(() => new Promise(resolve => { finish = resolve; }));
    await f.press(saveBoth);
    const back = f.button(backLabel)!;
    back.focus();
    finish({ ...request.input, attachments: valid.attachments, folder });
    await settle();
    expect(f.button(backLabel)).toBe(back);
    expect(document.activeElement).toBe(back);
    expect(f.inputs(exportCommand)).toHaveLength(1);
    expect(f.continuation).not.toHaveBeenCalled();
  });

  it('rechecks once, exports once and preserves the review and later focus without copying automatically', async () => {
    const f = await opened();
    const clipboard = vi.fn().mockResolvedValue(undefined);
    const previous = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
    Object.defineProperty(navigator, 'clipboard', {configurable: true, value: {writeText: clipboard}});
    try {
      const digest = f.host.querySelector<HTMLDetailsElement>('.packet-attachment details')!;
      digest.open = true;
      let done!: (value: unknown) => void;
      f.exported(() => new Promise(resolve => { done = resolve; }));
      const save = f.button(saveBoth)!;
      save.focus(); save.click(); save.click();
      await settle();
      expect(f.inputs(command)).toEqual([request, request]);
      expect(f.inputs(exportCommand)).toEqual([{ input: { ...request.input, attachments: valid.attachments } }]);
      const later = digest.querySelector('summary')!;
      later.focus();
      done({ ...request.input, attachments: valid.attachments, folder }); await settle();
      expect(document.activeElement).toBe(later);
      expect(f.host.querySelector('.packet-attachment details')).toBe(digest);
      expect(digest.open).toBe(true);
      expect(f.host.textContent).toContain(folder);
      const pathField = f.host.querySelector<HTMLTextAreaElement>('.packet-attachment-location textarea');
      expect(pathField?.readOnly).toBe(true);
      expect(pathField?.value).toBe(folder);
      const group = pathField!.closest('[role=group]')!;
      expect(group).not.toBeNull();
      const feedback = group.querySelector('[role=status]')!;
      const savedStatus = save.nextElementSibling!;
      const savedMessage = 'Saved CV.docx and Cover letter.docx in a new local folder.';
      expect(savedStatus.textContent).toBe(savedMessage);
      expect(feedback.textContent).toBe('');
      const caption = group.querySelector('h3 > label');
      expect(caption?.textContent).toBe('Folder path for this visit');
      expect(Array.from(pathField!.labels)).toEqual([caption]);
      expect(pathField!.hasAttribute('aria-labelledby')).toBe(false);
      expect(document.getElementById(group.getAttribute('aria-labelledby')!)).toBe(caption?.parentElement);
      expect(f.host.textContent).toMatch(/paste.*file manager/i);
      expect(clipboard).not.toHaveBeenCalled();
      expect(f.available(saveBoth)).toBe(false);
      await f.press(copyPath);
      expect(clipboard).toHaveBeenCalledExactlyOnceWith(folder);
      expect(feedback.textContent).toBe('Folder path copied.');
      expect(savedStatus.textContent).toBe(savedMessage);
      clipboard.mockRejectedValueOnce(new Error('private clipboard diagnostic'));
      await f.press(copyPath);
      expect(f.host.textContent).toContain(folder);
      expect(feedback.textContent).toBe('Kareero could not copy the path. Select and copy the path by hand.');
      expect(group.querySelector('[role=status]')).toBe(feedback);
      expect(savedStatus.textContent).toBe(savedMessage);
      expect(f.host.querySelector('.packet-attachment-location textarea')).toBe(pathField);
      expect(pathField!.value).toBe(folder);
      expect(f.inputs(exportCommand)).toHaveLength(1);
      expect(f.host.textContent).not.toContain('private clipboard diagnostic');
      await f.press(backLabel);
      expect(document.activeElement).toBe(f.button(reviewLabel));
      expect(f.host.textContent).not.toContain(folder);
    } finally {
      if (previous) Object.defineProperty(navigator, 'clipboard', previous);
      else Reflect.deleteProperty(navigator, 'clipboard');
    }
  });

  it.each(['back', 'detached and returned', 'replaced attachment'] as const)(
    'withholds the write when the exact comparison is lost through %s during revalidation', async loss => {
      const f = await opened();
      let done!: (value: unknown) => void;
      f.response(() => new Promise(resolve => { done = resolve; }));
      await f.press(saveBoth);
      if (loss === 'back') await f.press(backLabel);
      if (loss === 'detached and returned') { f.host.remove(); document.body.append(f.host); }
      const result = structuredClone(valid);
      if (loss === 'replaced attachment') result.attachments[1].sha256 = 'f'.repeat(64);
      done(result); await settle();
      expect(f.inputs(exportCommand)).toEqual([]);
      if (loss === 'replaced attachment') expect(f.host.textContent).toMatch(/files changed or could not be verified/i);
    },
  );

  it('holds the original version export in place while a reviewed write finishes after Back', async () => {
    const f = await opened();
    let done!: (value: unknown) => void;
    f.exported(() => new Promise(resolve => { done = resolve; }));
    await f.press(saveBoth);
    await f.press(backLabel);
    const previous = 'Export Word documents';
    const original = f.button(previous)!;
    expect(f.available(previous)).toBe(false);
    original.focus();
    original.click();
    await settle();
    expect(f.inputs('export_application_packet')).toHaveLength(0);
    expect(f.inputs(exportCommand)).toHaveLength(1);
    done({ ...request.input, attachments: valid.attachments, folder });
    await settle();
    expect(f.button(previous)).toBe(original);
    expect(document.activeElement).toBe(original);
    expect(f.host.textContent).not.toContain(folder);
    expect(f.available(previous)).toBe(true);
    await f.press(previous);
    expect(f.inputs('export_application_packet')).toHaveLength(1);
  });

  it('never restores a completed write into a deliberately reopened review', async () => {
    const f = await opened();
    let done!: (value: unknown) => void;
    f.exported(() => new Promise(resolve => { done = resolve; }));
    await f.press(saveBoth);
    await f.press(backLabel);
    await f.press(reviewLabel);
    expect(f.available(saveBoth)).toBe(false);
    done({ ...request.input, attachments: valid.attachments, folder }); await settle();
    expect(f.host.textContent).not.toContain(folder);
    expect(f.available(saveBoth)).toBe(true);
    expect(f.inputs(exportCommand)).toHaveLength(1);
  });

  it('does not retry or display a folder after an unconfirmed export', async () => {
    const f = await opened();
    f.exported(() => { throw new Error('private native diagnostic'); });
    const save = f.button(saveBoth)!;
    await f.press(saveBoth);
    save.click(); await settle();
    expect(f.inputs(exportCommand)).toHaveLength(1);
    expect(f.host.textContent).toMatch(/files may already exist/i);
    expect(f.host.textContent).not.toContain('private native diagnostic');
    expectReceiptButtonLine(save);
    expect(f.button(copyPath)).toBeUndefined();
    expect(f.host.querySelector('.packet-attachment-location')).toBeNull();
  });
});
