// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createNativeCampaignPacket } from './native-campaign-document-packet';
import type { PacketContext } from './campaign-document-packet';
import type { WritingPreferenceAdapter } from './writing-preference-view-contract';
import { activateWritingControl, availableVisit, initialDirection, visibleButton, writingPreferenceFixture } from './writing-preference-parent.test-fixture';

const id = (n: number) => `123e4567-e89b-42d3-a456-${n.toString(16).padStart(12, '0')}`;
const context: PacketContext = { campaignId: id(1), assessmentId: id(2), selection: { goalId: id(3), vacancyId: id(4), postingIndex: null, revision: 'a'.repeat(64) } };
const doc = { fileVersionId: id(5), filename: 'original.pdf', format: 'pdf', interpretation: 'document', byteLength: 18, contentDigest: 'b'.repeat(64), parentVersionId: null };
const member = { role: 'cv', fileVersionId: doc.fileVersionId, filename: doc.filename, contentDigest: doc.contentDigest };
const identity = { authority: 'greenhouse', tenant: 'synthetic', postingId: '42' };
const version = { verificationId: id(9), responseSha256: 'd'.repeat(64), contentSha256: 'e'.repeat(64), textSha256: 'f'.repeat(64) };
const review = { operation: { packetVersionId: id(6), reviewDigest: 'c'.repeat(64) }, state: 'reviewed', binding: { campaignId: context.campaignId, assessmentId: context.assessmentId, selection: context.selection, members: [member], eligibility: { goalId: context.selection.goalId, assessmentId: context.assessmentId, vacancySourceIdentity: identity, observationRevision: { identity, ...version }, selectedFacts: [] }, source: { goalId: context.selection.goalId, vacancyId: context.selection.vacancyId, listingTitle: 'Synthetic opportunity', officialSource: { ...identity, ...version } } } };
const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
afterEach(() => document.body.replaceChildren());

function writingPacketCall() {
  return vi.fn(async (command: string) => {
    if (command === 'list_career_documents') return { documents: [], nextBefore: null };
    if (command === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
    if (command === 'list_profile_facts') return { facts: [] };
    if (command === 'list_campaign_materials') return { reviews: [], nextBefore: null };
    if (command === 'read_campaign_cv_draft') return null;
    throw new Error('Unexpected native command ' + command);
  });
}

describe('native campaign packet adapter', () => {
  it('uses the exact scoped native envelopes and does not write on opening', async () => {
    const calls: string[] = [];
    const call = vi.fn(async (command: string, _args: Record<string, unknown>) => {
      calls.push(command);
      if (command === 'list_career_documents') return { documents: [doc], nextBefore: null };
      if (command === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
      if (command === 'review_campaign_document_packet') return review;
      if (command === 'save_campaign_document_packet') return { ...review, state: 'saved' };
      throw new Error('unexpected command');
    });
    const root = document.createElement('main'); document.body.append(root);
    const controller = createNativeCampaignPacket({ context, onBack: vi.fn(), call }); controller.mount(root); await flush();
    expect(calls).toEqual(['list_career_documents', 'list_campaign_document_packets']);
    const choice = root.querySelector<HTMLInputElement>('input[type="checkbox"]')!;
    const label = choice.labels![0];
    expect(label.control).toBe(choice);
    expect(label.textContent).toContain(doc.fileVersionId);
    label.click();
    root.querySelector<HTMLInputElement>('input[type="radio"][value="cv"]')!.click(); root.querySelector<HTMLButtonElement>('[data-packet-focus="start"]')!.click(); await flush();
    expect(call).toHaveBeenCalledWith('review_campaign_document_packet', { input: { ...context, members: [member] } });
    root.querySelector<HTMLButtonElement>('[data-packet-focus="save"]')!.click(); await flush();
    expect(call).toHaveBeenCalledWith('save_campaign_document_packet', { input: { operation: review.operation } });
    expect(root.textContent).toContain('Nothing has been shared'); controller.dispose();
  });
  it('shows unavailable without inventing a native result', async () => {
    const call = vi.fn(async () => { throw new Error('unavailable'); }); const root = document.createElement('main'); document.body.append(root);
    const controller = createNativeCampaignPacket({ context, onBack: vi.fn(), call }); controller.mount(root); await flush();
    expect(root.textContent).toContain('could not be loaded'); expect(root.textContent).not.toContain('No saved PDF or Word documents were found');
    expect(call).toHaveBeenCalledTimes(2); controller.dispose();
  });
  it('opens local fact-based preparation from the adopted packet and returns focus', async () => {
    const calls: string[] = [];
    const call = vi.fn(async (command: string, _args: Record<string, unknown>) => {
      calls.push(command);
      if (command === 'list_career_documents') return { documents: [doc], nextBefore: null };
      if (command === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
      if (command === 'list_profile_facts') return { facts: [] };
      if (command === 'list_campaign_materials') return { reviews: [], nextBefore: null };
      if (command === 'read_campaign_cv_draft') return null;
      throw new Error('unexpected command');
    });
    const root = document.createElement('main'); document.body.append(root);
    const controller = createNativeCampaignPacket({ context, onBack: vi.fn(), call }); controller.mount(root); await flush();
    expect(calls).toEqual(['list_career_documents', 'list_campaign_document_packets']);
    const open = root.querySelector<HTMLButtonElement>('[data-packet-focus="prepare-material"]')!; open.focus(); open.click(); await flush();
    expect(root.textContent).toContain('does not use a model'); expect(calls).toContain('list_profile_facts');
    expect(calls.some(name => name === 'review_campaign_material' || name === 'save_campaign_material')).toBe(false);
    root.querySelector<HTMLButtonElement>('[data-material-focus="back"]')!.click(); await flush();
    expect((document.activeElement as HTMLElement).dataset.packetFocus).toBe('prepare-material'); controller.dispose();
  });
  it.each(['adapter', 'navigation'] as const)('keeps the normal standalone packet usable with only the writing %s supplied', async part => {
    const api = writingPreferenceFixture(), call = writingPacketCall();
    const navigate = vi.fn<(current: () => boolean) => void>();
    const host = document.createElement('main'); document.body.append(host);
    const controller = createNativeCampaignPacket({ context, onBack: vi.fn(), call,
      writingPreferences: part === 'adapter' ? api.adapter : undefined,
      onWritingCareerProfile: part === 'navigation' ? navigate : undefined });
    try {
      controller.mount(host); await flush();
      host.querySelector<HTMLButtonElement>('[data-packet-focus="prepare-material"]')!.click(); await flush();
      expect(host.querySelector('h1')?.textContent).toBe('Prepare a document');
      expect(visibleButton(host, 'Writing preferences')).toBeUndefined();
      expect(api.open).not.toHaveBeenCalled(); expect(navigate).not.toHaveBeenCalled();
      host.querySelector<HTMLButtonElement>('[data-material-focus="back"]')!.click(); await flush();
      expect(document.activeElement).toBe(host.querySelector('[data-packet-focus="prepare-material"]'));
      expect(call.mock.calls.some(([name]) => /^(review_|save_|send_)/.test(name))).toBe(false);
    } finally { controller.dispose(); }
  });
  it('retires the old writing visit across an actual preparation unmount and remount', async () => {
    const api = writingPreferenceFixture();
    let resolve!: (value: Awaited<ReturnType<WritingPreferenceAdapter['open']>>) => void;
    api.open.mockReturnValueOnce(new Promise<Awaited<ReturnType<WritingPreferenceAdapter['open']>>>(done => { resolve = done; }))
      .mockResolvedValueOnce(availableVisit('new-visit', { ...initialDirection, id: 'new-revision', text: 'Write in a formal tone.' }));
    const call = writingPacketCall();
    const host = document.createElement('main'); document.body.append(host);
    const navigate = vi.fn<(current: () => boolean) => void>();
    const options = { context, onBack: vi.fn(), call, writingPreferences: api.adapter, onWritingCareerProfile: navigate };
    const controller = createNativeCampaignPacket(options);
    try {
      controller.mount(host); await flush();
      host.querySelector<HTMLButtonElement>('[data-packet-focus="prepare-material"]')!.click(); await flush();
      activateWritingControl(host, 'Writing preferences'); await flush();
      const oldSignal = api.open.mock.calls[0][0], liveBeforeUnmount = oldSignal?.aborted;
      controller.unmount(); expect(host.querySelector('section.writing-preferences')).toBeNull();
      const retiredBeforeReply = oldSignal?.aborted;
      controller.mount(host); await flush(); activateWritingControl(host, 'Writing preferences'); await flush();
      const freshSignal = api.open.mock.calls[1][0];
      const current = host.querySelector('section.writing-preferences'), before = current?.textContent, focus = document.activeElement;
      expect(before).toContain('Write in a formal tone.');
      resolve(availableVisit('old-visit')); await flush();
      expect(host.querySelector('section.writing-preferences')).toBe(current);
      expect(current?.textContent).toBe(before); expect(host.textContent).not.toContain(initialDirection.text);
      expect(document.activeElement).toBe(focus);
      expect(api.retire).toHaveBeenCalledExactlyOnceWith('old-visit');
      expect(api.commit).not.toHaveBeenCalled(); expect(api.check).not.toHaveBeenCalled();
      expect(call.mock.calls.some(([name]) => /^(review_|save_|send_)/.test(name))).toBe(false);
      const freshAfterOld = freshSignal?.aborted;
      controller.dispose(); expect(api.retire.mock.calls).toEqual([['old-visit'], ['new-visit']]);
      expect(oldSignal).toBeInstanceOf(AbortSignal); expect(freshSignal).toBeInstanceOf(AbortSignal); expect(freshSignal).not.toBe(oldSignal);
      expect([liveBeforeUnmount, retiredBeforeReply, freshAfterOld, freshSignal?.aborted]).toEqual([false, true, false, true]);
      expect(navigate).not.toHaveBeenCalled();
    } finally { controller.dispose(); }
  });
  it.each(['back', 'locate-file', 'stale-panta'] as const)('returns a reviewed letter alongside an unchanged original via %s', async route => {
    const fact = { id: id(10), revision: id(11), kind: 'employment', contribution: 'Organised inventory.', source: 'Synthetic note', confirmedAt: '2026-12-01T09:00:00.000Z' };
    let operation: { operationId: string; reviewDigest: string };
    const created = { fileVersionId: id(13), filename: 'Cover letter.docx', format: 'docx', interpretation: 'document', byteLength: 200, contentDigest: '2'.repeat(64), parentVersionId: null, duplicateOf: null };
    const copy = { ...created, fileVersionId: id(14), duplicateOf: created.fileVersionId };
    let hasCreated = false;
    const call = vi.fn(async (command: string, args: Record<string, unknown>) => {
      if (command === 'list_career_documents') return { documents: hasCreated ? [copy, created, doc] : [doc], nextBefore: null };
      if (command === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
      if (command === 'list_profile_facts') return { facts: [fact] };
      if (command === 'list_campaign_materials') return { reviews: [], nextBefore: null };
      if (command === 'read_campaign_cv_draft') return null;
      if (command === 'review_campaign_material') { const input = args.input as { operationId: string }; operation = { operationId: input.operationId, reviewDigest: '1'.repeat(64) }; return { operation, contentDigest: created.contentDigest, state: 'reviewed', document: null, draft: { request: input, facts: [fact], paragraphs: [{ text: 'Synthetic opportunity', provenance: { kind: 'opportunity' } }, { text: fact.contribution, provenance: { kind: 'fact', id: fact.id, revision: fact.revision } }], eligibility: review.binding.eligibility, source: review.binding.source } }; }
      if (command === 'save_campaign_material') { expect(args.input).toEqual({ operation }); hasCreated = true; return { operation, document: created }; }
      if (command === 'review_campaign_document_packet') return { ...review, binding: { ...review.binding, members: (args.input as { members: unknown }).members } };
      throw new Error('unexpected command');
    });
    const root = document.createElement('main'); document.body.append(root);
    const check = vi.fn().mockResolvedValueOnce(true).mockResolvedValue(false);
    const stale = route === 'stale-panta';
    const controller = createNativeCampaignPacket({
      context: stale ? { pantaContextId: id(50), assessmentId: context.assessmentId, selection: context.selection } : context,
      checkPrepareMaterial: stale ? check : undefined, onBack: vi.fn(), call,
    });
    controller.mount(root); await flush();
    const choice = (file: string) => root.querySelector<HTMLInputElement>(`[data-packet-focus="doc-${file}"]`)!;
    if (route === 'locate-file') {
      choice(doc.fileVersionId).click();
      root.querySelector<HTMLInputElement>(`[data-packet-focus="role-${doc.fileVersionId}-cv"]`)!.click();
    }
    root.querySelector<HTMLButtonElement>('[data-packet-focus="prepare-material"]')!.click(); await flush();
    const lang = root.querySelector<HTMLInputElement>('[data-material-focus="language"]')!; lang.value = 'en'; lang.dispatchEvent(new Event('input')); root.querySelector<HTMLInputElement>(`[data-material-focus="fact-${fact.id}"]`)!.click(); root.querySelector<HTMLButtonElement>('[data-material-focus="review"]')!.click(); await flush();
    root.querySelector<HTMLButtonElement>('[data-material-focus="save"]')!.click(); await flush();
    if (route === 'back') {
      root.querySelector<HTMLButtonElement>('[data-material-focus="back"]')!.click(); await flush();
      choice(doc.fileVersionId).click();
      root.querySelector<HTMLInputElement>(`[data-packet-focus="role-${doc.fileVersionId}-cv"]`)!.click();
    } else {
      const find = root.querySelector<HTMLButtonElement>('[data-material-focus="locate-file"]')!;
      expect(find.textContent).toBe('Find this file in my packet');
      const before = call.mock.calls.length;
      find.focus();
      find.click();
      await flush();
      if (stale) {
        expect(check).toHaveBeenCalledTimes(2);
        expect(call.mock.calls).toHaveLength(before);
        expect(document.activeElement).toBe(find);
        expect(root.textContent).toContain(created.fileVersionId);
        expect(root.querySelector('[data-packet-focus="library"]')).toBeNull();
        controller.dispose();
        return;
      }
      expect(call.mock.calls.slice(before)).toEqual([
        ['list_career_documents', { input: { before: null } }],
        ['list_campaign_document_packets', { input: { goalId: context.selection.goalId, before: null } }],
      ]);
      expect(document.activeElement).toBe(choice(created.fileVersionId));
      expect(choice(created.fileVersionId).checked).toBe(false);
      expect(choice(copy.fileVersionId).checked).toBe(false);
      expect(choice(doc.fileVersionId).checked).toBe(true);
      expect(root.querySelector<HTMLInputElement>(`[data-packet-focus="role-${doc.fileVersionId}-cv"]`)!.checked).toBe(true);
    }
    root.querySelector<HTMLInputElement>(`[data-packet-focus="doc-${created.fileVersionId}"]`)!.click();
    root.querySelector<HTMLInputElement>('[data-packet-focus="role-' + created.fileVersionId + '-cover_letter"]')!.click();
    root.querySelector<HTMLButtonElement>('[data-packet-focus="start"]')!.click(); await flush();
    // The refreshed library is [copy, created, doc]. Review follows library order, skipping the unchecked copy.
    const letter = { role: 'cover_letter', fileVersionId: created.fileVersionId, filename: created.filename, contentDigest: created.contentDigest };
    expect(call.mock.calls.filter(([name]) => name === 'review_campaign_document_packet')).toEqual([
      ['review_campaign_document_packet', { input: { ...context, members: [letter, member] } }],
    ]);
    expect(root.textContent).toContain(`Version ${doc.fileVersionId}`); expect(root.textContent).toContain(`Version ${created.fileVersionId}`); controller.dispose();
  });
});

it.each(['Campaign', 'Panta'])('keeps the exact %s file choice across a document preparation return', async entry => {
  const scope = entry === 'Campaign' ? context : {
    pantaContextId: id(15), assessmentId: context.assessmentId, selection: context.selection,
  };
  const cv = { ...doc, filename: 'CV variant.docx', format: 'docx' };
  const copy = { ...cv, fileVersionId: id(35), duplicateOf: cv.fileVersionId };
  let files = [cv, copy];
  const call = vi.fn(async (command: string, args: Record<string, unknown>) => {
    if (command === 'list_career_documents') return { documents: files, nextBefore: null };
    if (command === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
    if (command === 'list_profile_facts') return { facts: [] };
    if (command === 'list_campaign_materials') return { reviews: [], nextBefore: null };
    if (command === 'read_campaign_cv_draft') return null;
    if (command === 'review_campaign_document_packet') return {
      ...review, binding: { ...scope, members: (args.input as { members: unknown }).members,
        source: review.binding.source, eligibility: review.binding.eligibility },
    };
    throw new Error('Unexpected command ' + command);
  });
  const host = document.createElement('main'); document.body.append(host);
  const controller = createNativeCampaignPacket({ context: scope, onBack: vi.fn(), call });
  const control = (key: string) => host.querySelector<HTMLButtonElement>(`[data-packet-focus="${key}"]`)!;
  try {
    controller.mount(host); await flush();
    control('doc-' + copy.fileVersionId).click();
    const option = () => host.querySelector<HTMLInputElement>(`[data-packet-focus="role-${copy.fileVersionId}-other"]`)!;
    option().click();
    control('prepare-material').click(); await flush();
    files = [copy, cv];
    host.querySelector<HTMLButtonElement>('[data-material-focus="back"]')!.click(); await flush();
    expect(document.activeElement).toBe(control('prepare-material'));
    expect(option().checked).toBe(true);
    expect(host.textContent).toContain(copy.fileVersionId);
    expect(call.mock.calls.some(([name]) => name.startsWith('review_'))).toBe(false);
    control('start').click(); await flush();
    expect(call).toHaveBeenCalledWith('review_campaign_document_packet', { input: { ...scope,
      members: [{ fileVersionId: copy.fileVersionId, role: 'other', filename: copy.filename, contentDigest: copy.contentDigest }] } });
    expect(call.mock.calls.every(([name]) => !name.startsWith('save_'))).toBe(true);
  } finally { controller.dispose(); }
});

describe.each(['Campaign', 'Panta'])('%s return after checking saved work', route => {
  const scope: PacketContext = route === 'Campaign' ? context : {
    pantaContextId: id(45), assessmentId: context.assessmentId, selection: context.selection,
  };
  const first = { ...doc, filename: 'CV variant.docx', format: 'docx' };
  const second = { ...first, fileVersionId: id(46), duplicateOf: first.fileVersionId };
  const earlier = { ...review, state: 'saved', binding: {
    ...scope, members: [{ ...member, filename: first.filename }], eligibility: review.binding.eligibility,
    source: review.binding.source,
  } };
  const chosen = { role: 'cover_letter', fileVersionId: second.fileVersionId,
    filename: second.filename, contentDigest: second.contentDigest };

  function setup() {
    let finishSources!: (reply: { facts: unknown[] }) => void;
    let finishDraft!: (reply: null) => void;
    const facts = new Promise<{ facts: unknown[] }>(resolve => { finishSources = resolve; });
    const draft = new Promise<null>(resolve => { finishDraft = resolve; });
    const call = vi.fn(async (command: string, args: Record<string, unknown>) => {
      if (command === 'list_career_documents') return { documents: [first, second], nextBefore: null };
      if (command === 'list_campaign_document_packets') return { packets: [earlier], nextBefore: null };
      if (command === 'list_profile_facts') return facts;
      if (command === 'list_campaign_materials') return { reviews: [], nextBefore: null };
      if (command === 'read_campaign_cv_draft') return draft;
      if (command === 'present_campaign_document_packet') return earlier;
      if (command === 'review_campaign_document_packet') return {
        ...review, operation: { ...review.operation, packetVersionId: id(47) },
        binding: { ...earlier.binding, members: (args.input as { members: unknown }).members },
      };
      throw Error('Unexpected command ' + command);
    });
    const check = vi.fn(async () => true);
    const announce = vi.fn();
    const host = document.createElement('main');
    document.body.append(host);
    const controller = createNativeCampaignPacket({
      context: scope, onBack: vi.fn(), call, announce, checkPrepareMaterial: route === 'Panta' ? check : undefined,
    });
    const packet = <T extends HTMLElement = HTMLButtonElement>(key: string) =>
      host.querySelector<T>(`[data-packet-focus="${key}"]`)!;
    const back = (target = host) => target.querySelector<HTMLButtonElement>('[data-material-focus="back"]')!;
    controller.mount(host);
    return { finishSources, finishDraft, call, check, announce, host, controller, packet, back };
  }

  it.each(['source', 'draft'])('keeps the active Back when the %s read settles first', async firstRead => {
    const app = setup();
    try {
      await flush();
      const { packet, call } = app;
      packet('doc-' + second.fileVersionId).click();
      const role = () => packet<HTMLInputElement>('role-' + second.fileVersionId + '-cover_letter');
      role().click();
      const prepare = packet('prepare-material');
      prepare.focus(); prepare.click(); await flush();
      const back = app.back();
      const intro = back.previousElementSibling!.firstChild!;
      back.focus();
      const selection = document.getSelection()!;
      selection.setBaseAndExtent(intro, 12, intro, 3);

      const settle = (read: string) => read === 'source' ? app.finishSources({ facts: [] }) : app.finishDraft(null);
      settle(firstRead); await flush();
      expect.soft(app.back()).toBe(back);
      settle(firstRead === 'source' ? 'draft' : 'source'); await flush();
      expect.soft(app.back()).toBe(back);
      expect.soft(document.activeElement).toBe(back);
      expect.soft(selection.anchorNode).toBe(intro);
      expect.soft([selection.anchorOffset, selection.focusOffset]).toEqual([12, 3]);
      expect(app.check).toHaveBeenCalledTimes(route === 'Panta' ? 1 : 0);
      expect(app.announce).not.toHaveBeenCalled();
      selection.removeAllRanges();

      back.click(); await flush();
      expect(document.activeElement).toBe(packet('prepare-material'));
      packet('refresh-all').click(); await flush();
      expect(packet<HTMLInputElement>('doc-' + first.fileVersionId).checked).toBe(false);
      expect(packet<HTMLInputElement>('doc-' + second.fileVersionId).checked).toBe(true);
      expect(role().checked).toBe(true);
      packet('open-' + earlier.operation.packetVersionId).click(); await flush();
      expect(call.mock.calls.filter(([name]) => name === 'present_campaign_document_packet')).toEqual([
        ['present_campaign_document_packet', { input: { operation: earlier.operation } }],
      ]);
      expect(app.host.querySelector('[data-packet-focus="review"]')?.parentElement?.textContent).toContain('CV · Version ' + first.fileVersionId);
      expect(role().checked).toBe(true);
      expect(call.mock.calls.filter(([name]) => /^(review_|save_|stage_|send_|submit_)/.test(name))).toEqual([]);
      packet('start').click(); await flush();
      expect(call).toHaveBeenCalledWith('review_campaign_document_packet', { input: { ...scope, members: [chosen] } });
    } finally { document.getSelection()?.removeAllRanges(); app.controller.dispose(); }
  });

  it.each(['unmount', 'replace'])('rejects a reconnected Back from the previous material host after %s', async mode => {
    const app = setup();
    const next = document.createElement('main'); document.body.append(next);
    try {
      await flush();
      const prepare = app.packet('prepare-material');
      prepare.focus(); prepare.click(); await flush();
      const retired = app.back();
      if (mode === 'unmount') app.controller.unmount();
      app.controller.mount(next);
      const current = app.back(next);
      expect(current).not.toBe(retired);
      next.append(retired);
      const before = app.call.mock.calls.length;
      retired.click(); await flush();
      expect.soft(app.back(next)).toBe(current);
      expect.soft(app.call.mock.calls).toHaveLength(before);
      const names = () => app.call.mock.calls.map(([name]) => name);
      const packets = () => names().filter(name => name === 'list_campaign_document_packets').length;
      const beforeBack = packets();
      current.focus(); current.click(); await flush();
      expect(next.querySelector('[data-packet-focus="prepare-material"]')).toBe(document.activeElement);
      retired.click(); current.click(); await flush();
      expect(packets()).toBe(beforeBack + 1);
      expect(names().filter(name => /^(review_|save_|stage_|send_|submit_)/.test(name))).toEqual([]);
    } finally { app.finishSources({ facts: [] }); app.finishDraft(null); app.controller.dispose(); }
  });
});

describe('reading the packet during a Panta document entry check', () => {
  const second = { ...doc, fileVersionId: id(82), duplicateOf: doc.fileVersionId };
  const entry = 'prepare-material';
  const page = document.documentElement;
  let controller: ReturnType<typeof createNativeCampaignPacket>;
  afterEach(() => {
    controller.dispose();
    document.getSelection()?.removeAllRanges();
    page.scrollTop = page.scrollLeft = 0;
    vi.restoreAllMocks();
  });

  async function visit(reviewsUnavailable = false) {
    const host = document.createElement('main'); document.body.append(host);
    const calls: string[] = [];
    const call = async (command: string) => {
      calls.push(command);
      if (command === 'list_career_documents') return { documents: [doc, second], nextBefore: null };
      if (command === 'list_campaign_document_packets') return reviewsUnavailable ? null : { packets: [], nextBefore: null };
      if (command === 'list_profile_facts') return { facts: [] };
      if (command === 'list_campaign_materials') return { reviews: [], nextBefore: null };
      if (command === 'read_campaign_cv_draft') return null;
      throw new Error('Unexpected command ' + command);
    };
    const pending: Array<(outcome: string) => void> = [];
    const check = vi.fn(() => new Promise<boolean>((resolve, reject) => {
      pending.push(outcome => outcome === 'error' ? reject(new Error('Unavailable')) : resolve(outcome === 'accepted'));
    }));
    const announce = vi.fn();
    controller = createNativeCampaignPacket({
      context: { pantaContextId: id(81), assessmentId: context.assessmentId, selection: context.selection },
      onBack: vi.fn(), checkPrepareMaterial: check, call, announce,
    });
    const mount = async () => { controller.mount(host); await flush(); };
    const control = (key: string) => host.querySelector<HTMLButtonElement>(`[data-packet-focus="${key}"]`)!;
    const role = () => host.querySelector<HTMLInputElement>(`[data-packet-focus="role-${second.fileVersionId}-cover_letter"]`)!;
    const exactChoice = () => {
      expect(host.querySelector<HTMLInputElement>(`[data-packet-focus="doc-${second.fileVersionId}"]`)?.checked).toBe(true);
      expect(host.querySelector<HTMLInputElement>(`[data-packet-focus="doc-${doc.fileVersionId}"]`)?.checked).toBe(false);
      expect(role().checked).toBe(true);
    };
    await mount();
    control('doc-' + second.fileVersionId).click();
    role().click();
    control(entry).focus();
    return { host, calls, pending, announce, check, control, mount, exactChoice };
  }

  const reason = 'This saved Panta vacancy has changed or cannot be checked. Return to the shortlist or open Document review history.';
  function expectReason(action: HTMLButtonElement, revisit = false) {
    expect(document.activeElement).toBe(action);
    expect(action.textContent).toBe('Prepare a document from confirmed facts');
    const explanation = action.nextElementSibling;
    expect(explanation?.textContent).toBe(reason);
    expect(action.hasAttribute('aria-labelledby')).toBe(false);
    if (revisit) {
      expect(action.getAttribute('aria-label')).toBeNull();
      expect(document.getElementById(action.getAttribute('aria-describedby') ?? '')).toBe(explanation);
    } else {
      expect(action.getAttribute('aria-label')).toBe(action.textContent + '. ' + reason);
      expect(action.hasAttribute('aria-describedby')).toBe(false);
    }
    expect(explanation?.closest('[hidden], [aria-hidden=true], [role=status], [role=alert], [aria-live]')).toBeNull();
    expect(action.parentElement?.textContent?.split(reason)).toHaveLength(2);
  }

  it.each(['refused', 'error'])('identifies only the current %s result through recheck, revisit and successful return', async outcome => {
    const { control, calls, pending, announce, host, exactChoice } = await visit(true);
    const first = calls.slice();
    announce.mockClear();
    control('back').focus(); // Assistive activation without moving focus first.
    control(entry).click();
    pending[0](outcome); await flush();
    for (let turn = 1; turn <= 2; turn++) {
      expectReason(control(entry));
      expect(host.textContent).toContain('Saved reviews are unavailable');
      control('back').focus();
      expect(control('back').hasAttribute('aria-describedby')).toBe(false);
      control(entry).focus(); expectReason(control(entry), true);
      expect(announce).not.toHaveBeenCalled();
      expect(calls).toEqual(first);
      control(entry).click();
      expect(control(entry).hasAttribute('aria-describedby')).toBe(false);
      expect(control(entry).hasAttribute('aria-label')).toBe(false);
      expect(host.textContent).not.toContain(reason);
      pending[turn](turn === 1 ? outcome : 'accepted'); await flush();
    }
    host.querySelector<HTMLButtonElement>('[data-material-focus="back"]')!.click(); await flush();
    expect(document.activeElement).toBe(control(entry)); exactChoice();
    expect(control(entry).hasAttribute('aria-describedby')).toBe(false);
    expect(host.textContent).not.toContain(reason);
    expect(announce.mock.calls.flat()).not.toContain(reason);
  });

  it.each(['blur', 'hidden', 'Back', 'new check', 'unmount', 'disposal', 'remount', 'refresh'])(
    'retires the first audible explanation on %s without another announcement', async leave => {
      const { control, pending, announce, mount } = await visit();
      control(entry).click(); pending[0]('refused'); await flush();
      const answered = control(entry);
      expectReason(answered);
      if (leave === 'hidden') {
        const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
        document.dispatchEvent(new Event('visibilitychange')); hidden.mockReturnValue(false);
      } else if (leave === 'blur') window.dispatchEvent(new Event('blur'));
      else if (leave === 'Back') control('back').focus();
      else if (leave === 'new check') answered.click();
      else if (leave === 'refresh') control('refresh-all').click();
      else if (leave === 'unmount') controller.unmount();
      else if (leave === 'remount') await mount();
      else controller.dispose();
      await flush();
      expect(answered.hasAttribute('aria-label')).toBe(false);
      expect(announce).not.toHaveBeenCalled();
      if (['Back', 'hidden', 'blur'].includes(leave)) {
        answered.focus(); expectReason(answered, true);
      } else if (control(entry)) {
        expect(control(entry).hasAttribute('aria-label')).toBe(false);
        expect(control(entry).hasAttribute('aria-describedby')).toBe(false);
      }
    },
  );

  it('keeps only a newer explanation through a stale first reply', async () => {
    const { control, pending, announce } = await visit();
    control(entry).click(); control('back').focus(); control(entry).focus();
    control(entry).click(); pending[1]('error'); await flush();
    const newer = control(entry);
    expectReason(newer);
    pending[0]('refused'); await flush();
    expect(control(entry)).toBe(newer); expectReason(newer);
    expect(pending).toHaveLength(2); expect(announce).not.toHaveBeenCalled();
  });

  it.each(['same', 'upper', 'lower', 'short', 'later'])('keeps the active refusal in view for %s placement', async mode => {
    const { control, pending, host, announce } = await visit();
    const buttonTop = mode === 'upper' ? 3 : mode === 'same' ? 21 : 192;
    const bottom = buttonTop + (mode === 'short' ? 612 : 367);
    page.scrollLeft = 29; page.scrollTop = 500;
    vi.spyOn(page, 'clientHeight', 'get').mockReturnValue(480);
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const top = buttonTop + 500 - page.scrollTop;
      if (this.dataset.packetFocus === entry) return new DOMRect(14, top, 590, 96);
      if (this.textContent === reason) return new DOMRect(14, top + 120, 590, bottom - buttonTop - 120);
      return new DOMRect();
    });
    if (mode === 'later') host.addEventListener('focusin', () => {
      control('back').focus(); page.scrollTop = 631;
    }, { once: true });
    control(entry).click(); pending[0]('refused'); await flush();
    expect(page.scrollLeft).toBe(29);
    if (mode === 'later') {
      expect(document.activeElement).toBe(control('back'));
      expect(page.scrollTop).toBe(631);
      expect(announce).not.toHaveBeenCalled();
      return;
    }
    const now = control(entry).getBoundingClientRect();
    expect(now.top).toBeGreaterThanOrEqual(6);
    if (mode === 'same') expect(page.scrollTop).toBe(500);
    if (mode === 'short') expect(now.top).toBeLessThan(30);
    else expect(bottom + 500 - page.scrollTop).toBeLessThanOrEqual(480);
    expectReason(control(entry));
    expect(announce).not.toHaveBeenCalled();
  });

  const waiting = ['waiting', 'duplicate', 'initiating keyup', 'initiating release', 'unchanged scroll'];
  const interrupted = ['later focus', 'focus return', 'wheel', 'touchstart', 'touchmove', 'horizontal return',
    'vertical return', 'displaced', 'copy', 'range', 'range cleared', 'copy and clear', 'press', 'release',
    'cancel', 'second press', 'hidden', 'window blur', 'detached button', 'remount', 'unmount', 'disposal'];

  describe.each(['Enter', 'NumpadEnter'])('one Panta entry for held %s', code => {
    const other = code === 'Enter' ? 'NumpadEnter' : 'Enter';
    const event = (type: string, physical = code, extra: KeyboardEventInit = {}) => new KeyboardEvent(type, {
      bubbles: true, cancelable: true, key: 'Enter', code: physical, location: physical === 'NumpadEnter' ? 3 : 0, ...extra,
    });
    const down = (button: HTMLButtonElement, extra: KeyboardEventInit = {}, physical = code) => {
      const key = event('keydown', physical, extra);
      button.dispatchEvent(key);
      if (!key.defaultPrevented) button.click(); // Simulate ordinary button activation after all handlers.
      return key;
    };
    const up = (physical = code) => document.dispatchEvent(event('keyup', physical));
    const modifier = (phase: 'down' | 'up', key: string) => {
      document.activeElement?.dispatchEvent(new KeyboardEvent('key' + phase, { key, bubbles: true }));
    };

    it.each(['pending', 'refused', 'error', 'accepted'])('covers %s when the first reply precedes release', async phase => {
      const { control, pending, announce, calls, host } = await visit();
      down(control(entry));
      if (phase !== 'pending') { pending[0](phase); await flush(); }
      const target = phase === 'accepted'
        ? host.querySelector<HTMLButtonElement>('[data-material-focus="back"]')! : control(entry);
      target.focus();
      for (let i = 0; i < 3; i++) down(target, { repeat: true });
      expect(pending).toHaveLength(1);
      expect(document.activeElement).toBe(target);
      up();
      if (phase === 'pending') { pending[0]('accepted'); await flush(); }
      if (phase === 'accepted' || phase === 'pending') {
        expect(calls.filter(name => name === 'list_profile_facts')).toHaveLength(1);
        expect(host.querySelector('h1')!.textContent).toBe('Prepare a document');
        expect(announce).not.toHaveBeenCalled();
      } else {
        expectReason(control(entry));
        expect(announce).not.toHaveBeenCalled();
        expect(calls).not.toContain('list_profile_facts');
        expect(down(control(entry)).defaultPrevented).toBe(false); up();
        expect(pending).toHaveLength(2);
      }
    });

    it.each(['Shift', 'Control', 'Alt', 'Meta', 'CapsLock', 'NumLock'])('survives %s resets in both directions', async key => {
      const { control, pending, host } = await visit();
      down(control(entry));
      modifier('down', key);
      down(control(entry), { repeat: false, shiftKey: key === 'Shift' });
      modifier('up', key);
      down(control(entry), { repeat: false });
      down(control(entry), { repeat: true });
      up();
      expect(pending).toHaveLength(1);
      pending[0]('accepted'); await flush();
      expect(host.querySelector('h1')!.textContent).toBe('Prepare a document');
    });

    it.each(['capture', 'target', 'bubble', 'orphan'])('does not turn a %s cancellation or repeat into a lookup', async phase => {
      const { control, pending } = await visit();
      const start = control(entry);
      if (phase !== 'orphan') {
        const cancel = (key: Event) => key.preventDefault();
        const target = phase === 'target' ? start : window;
        target.addEventListener('keydown', cancel, { capture: phase === 'capture', once: true });
        expect(down(start).defaultPrevented).toBe(true);
        modifier('down', 'Shift'); modifier('up', 'Shift');
        down(start, { repeat: false });
      }
      down(start, { repeat: true }); up();
      expect(pending).toHaveLength(0);
      start.click(); expect(pending).toHaveLength(1);
    });

    it.each(['copy', 'wheel', 'focus', 'selection', 'hidden', 'blur'])('keeps %s in charge after a repeat', async action => {
      const { control, pending, announce, host } = await visit();
      const start = control(entry);
      down(start);
      if (action === 'focus') { control('back').focus(); start.focus(); }
      if (action === 'copy' || action === 'wheel') start.dispatchEvent(new Event(action, { bubbles: true }));
      if (action === 'selection') {
        const text = host.querySelector('.packet-file-choice label')!.firstChild!;
        document.getSelection()!.setBaseAndExtent(text, 6, text, 0);
        document.dispatchEvent(new Event('selectionchange'));
      }
      if (action === 'hidden') {
        const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
        document.dispatchEvent(new Event('visibilitychange')); hidden.mockReturnValue(false);
        document.dispatchEvent(new Event('visibilitychange'));
      }
      if (action === 'blur') { window.dispatchEvent(new Event('blur')); window.dispatchEvent(new Event('focus')); }
      down(start, { repeat: true }); up();
      expect(pending).toHaveLength(1);
      pending[0]('refused'); await flush();
      expect(announce).not.toHaveBeenCalled();
      expect(start.isConnected).toBe(true);
    });

    it('never borrows the opposite release or a previous visit', async () => {
      const { control, pending, mount } = await visit();
      down(control(entry), { code: '' }); up(other);
      down(control(entry), { repeat: true, code: '' });
      expect(pending).toHaveLength(1);
      down(control(entry), {}, other);
      expect(pending).toHaveLength(2);
      up(); down(control(entry), { repeat: true }, other);
      expect(pending).toHaveLength(2);
      up(other); down(control(entry)); expect(pending).toHaveLength(3);
      modifier('down', 'Shift');
      controller.unmount(); await mount(); control(entry).focus();
      down(control(entry)); up(); expect(pending).toHaveLength(4);
    });

    it('permits a fresh press after a lost release with no witnessed reset', async () => {
      const { control, pending } = await visit();
      down(control(entry)); pending[0]('error'); await flush();
      down(control(entry), { repeat: false }); up();
      expect(pending).toHaveLength(2);
    });

    it('preserves ordinary fields and composition in preparation', async () => {
      const { control, pending, host } = await visit();
      down(control(entry)); pending[0]('accepted'); await flush();
      const input = host.querySelector<HTMLInputElement>('input')!; input.focus();
      for (const isComposing of [true, false]) {
        expect(input.dispatchEvent(event('keydown', code, { isComposing, repeat: true }))).toBe(true);
      }
      up();
    });
  });
  describe.each(['accepted', 'refused', 'error'])('%s response', outcome => {
    it.each([...waiting, ...interrupted])('respects %s without changing another visit', async mode => {
      const { control, calls, check, announce, host, pending, mount, exactChoice } = await visit();
      const start = control(entry), line = host.querySelector('.packet-file-choice label')!, text = line.firstChild!;
      const selection = document.getSelection()!;
      const point = (node: Element, action: string, pointerId = 1) => node.dispatchEvent(new PointerEvent(
        action, { button: 0, pointerId, isPrimary: true, bubbles: true },
      ));
      const scroll = (x: number, y: number) => {
        page.scrollTop = y; page.scrollLeft = x; document.dispatchEvent(new Event('scroll'));
      };
      if (mode === 'initiating release') point(start, 'pointerdown');
      if (mode === 'initiating keyup') start.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
      start.click(); await flush();
      if (mode === 'duplicate') start.click();
      if (mode === 'initiating keyup') start.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', bubbles: true }));
      if (mode === 'initiating release') point(start, 'pointerup');
      if (mode === 'unchanged scroll') scroll(0, 0);
      if (mode === 'later focus' || mode === 'focus return') control('back').focus();
      if (mode === 'focus return') start.focus();
      if (mode === 'horizontal return') { scroll(48, 0); scroll(0, 0); }
      if (mode === 'vertical return') { scroll(0, 183); scroll(0, 0); }
      if (mode === 'displaced') scroll(0, 183);
      if (['copy', 'wheel', 'touchstart', 'touchmove'].includes(mode)) line.dispatchEvent(new Event(mode, { bubbles: true }));
      if (['range', 'range cleared', 'copy and clear'].includes(mode)) {
        selection.setBaseAndExtent(text, 8, text, 1);
        document.dispatchEvent(new Event('selectionchange'));
        if (mode === 'copy and clear') line.dispatchEvent(new Event('copy', { bubbles: true }));
        if (mode !== 'range') { selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); }
      }
      if (['press', 'release', 'cancel', 'second press'].includes(mode)) {
        point(line, 'pointerdown');
        if (mode === 'release' || mode === 'second press') point(line, 'pointerup');
        if (mode === 'cancel') point(line, 'pointercancel');
        if (mode === 'second press') point(line, 'pointerdown', 2);
      }
      if (mode === 'hidden') {
        const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
        document.dispatchEvent(new Event('visibilitychange')); hidden.mockReturnValue(false);
        document.dispatchEvent(new Event('visibilitychange'));
      }
      if (mode === 'window blur') { window.dispatchEvent(new Event('blur')); window.dispatchEvent(new Event('focus')); }
      if (mode === 'detached button') start.replaceWith(start.cloneNode(true));
      if (mode === 'unmount' || mode === 'remount') controller.unmount();
      if (mode === 'remount') await mount();
      if (mode === 'disposal') controller.dispose();
      const prior = host.firstChild, current = document.activeElement, top = page.scrollTop, left = page.scrollLeft;
      const previousCalls = [...calls];
      announce.mockClear();
      pending[0](outcome); await flush(); await flush();
      expect(check).toHaveBeenCalledTimes(1);
      if (!waiting.includes(mode)) {
        expect(calls).toEqual(previousCalls);
        expect(announce).not.toHaveBeenCalled();
        expect(host.firstChild).toBe(prior);
        expect(document.activeElement).toBe(current);
        expect([page.scrollLeft, page.scrollTop]).toEqual([left, top]);
        if (mode === 'range') {
          expect(selection.anchorNode).toBe(text); expect(selection.focusNode).toBe(text);
          expect([selection.anchorOffset, selection.focusOffset]).toEqual([8, 1]);
        }
        if (!['unmount', 'disposal'].includes(mode)) exactChoice();
      } else if (outcome === 'accepted') {
        expect(calls.filter(name => name === 'list_profile_facts')).toHaveLength(1);
        expect(host.querySelector('h1')!.textContent).toBe('Prepare a document');
        host.querySelector<HTMLButtonElement>('[data-material-focus="back"]')!.click(); await flush();
        expect(document.activeElement).toBe(control(entry)); exactChoice();
      } else {
        expect(calls).toEqual(previousCalls);
        expectReason(control(entry));
        expect(announce).not.toHaveBeenCalled();
        expect(host.textContent).toContain('Document review history');
        expect(document.activeElement).toBe(control(entry)); exactChoice();
      }
    });

    it.each(['copy', 'remount'])('cannot retire or replace a new check after %s', async mode => {
      const { control, mount, pending, announce, calls, host } = await visit();
      control(entry).click();
      if (mode === 'remount') { controller.unmount(); await mount(); }
      else control(entry).dispatchEvent(new Event('copy', { bubbles: true }));
      const fresh = control(entry); fresh.focus(); fresh.click(); await flush();
      expect(pending).toHaveLength(2);
      pending[0](outcome); await flush();
      expect(announce).not.toHaveBeenCalled();
      expect(calls).not.toContain('list_profile_facts');
      expect(document.activeElement).toBe(fresh);
      fresh.click(); expect(pending).toHaveLength(2);
      pending[1]('accepted'); await flush(); await flush();
      expect(host.querySelector('h1')!.textContent).toBe('Prepare a document');
      expect(calls.filter(name => name === 'list_profile_facts')).toHaveLength(1);
    });
  });
});
