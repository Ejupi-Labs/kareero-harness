// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { createNativeCampaignPacket } from './native-campaign-document-packet';
import { draftContext, draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { flushRestore } from './campaign-cv-restore.test-fixture';
import type { GraphicalFileReference } from './campaign-cv-graphical-action';

let packet: ReturnType<typeof createNativeCampaignPacket> | undefined;
afterEach(() => { packet?.dispose(); packet = undefined; document.body.replaceChildren(); vi.restoreAllMocks(); });

it('offers the exact graphical operation to goal History from the mounted native packet workflow', async () => {
  const view = structuredClone(draftFixture());
  const requested: GraphicalFileReference[] = [];
  const handback = vi.fn((reference: GraphicalFileReference) => {
    requested.push(reference);
    packet?.dispose();
  });
  const call = vi.fn<(name: string, args: Record<string, unknown>) => Promise<unknown>>(async (name, args) => {
    const input = args.input as Record<string, unknown>;
    if (name === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
    if (name === 'list_career_documents') return { documents: [], nextBefore: null };
    if (name === 'list_profile_facts') return { facts: view.review.draft.facts };
    if (name === 'list_campaign_materials') return { reviews: [], nextBefore: null };
    if (name === 'read_campaign_cv_draft') return view;
    if (name === 'preview_campaign_cv_layout') return { ...input, paragraphs: view.review.draft.paragraphs, byteLength: 4157, contentDigest: 'a'.repeat(64) };
    if (name === 'campaign_cv_photo') {
      const action = input.action as { kind: string };
      if (action.kind === 'open') return { ...input, result: { outcome: 'ready', generation: null, photo: null, previewPng: null,
        canUndo: false, byteLength: 4157, contentDigest: 'a'.repeat(64) } };
      if (action.kind === 'retire') return { ...input, result: null };
    }
    if (name === 'campaign_graphical_cv_file' && input.kind === 'review') throw Error('unavailable');
    throw Error(name);
  });
  const host = document.body.appendChild(document.createElement('main'));
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const options = { context: draftContext, onBack: vi.fn(), call, onGraphicalHistory: handback };
  packet = createNativeCampaignPacket(options); packet.mount(host); await flushRestore();
  const control = (attribute: string, value: string) => host.querySelector<HTMLButtonElement>(`[${attribute}="${value}"]`)!;
  const button = (label: string) => [...host.querySelectorAll<HTMLButtonElement>('button')].find(item => item.textContent === label && !item.hidden)!;
  const click = async (target: HTMLButtonElement) => { expect(target).toBeTruthy(); target.focus(); target.click(); await flushRestore(); };
  await click(control('data-packet-focus', 'prepare-material'));
  await click(control('data-material-focus', 'open-cv-draft'));
  await click(control('data-cv-focus', 'compare-layouts'));
  const radio = [...host.querySelectorAll<HTMLInputElement>('input[type=radio]')].find(node => node.labels?.[0]?.textContent?.trim() === 'Graphical')!;
  radio.click(); await click(button('Preview layout')); await click(button('Review graphical CV'));
  expect(requested).toHaveLength(0);
  const request = call.mock.calls.find(([name]) => name === 'campaign_graphical_cv_file')![1].input as { requestId: string };
  const history = button('Document review history');
  await click(history);
  expect(handback).toHaveBeenCalledExactlyOnceWith({ goalId: draftContext.selection.goalId, requestId: request.requestId, reviewDigest: null });
  history.click();
  expect(requested).toHaveLength(1);
  expect(call.mock.calls.filter(([name]) => name === 'campaign_graphical_cv_file')).toHaveLength(1);
  expect(call.mock.calls.filter(([name]) => name === 'campaign_cv_photo').map(([, args]) =>
    (args.input as { action: { kind: string } }).action.kind)).toEqual(['open', 'retire']);
  expect(call.mock.calls.some(([name]) => name === 'save_campaign_material' || name === 'save_campaign_cv_draft_export')).toBe(false);
  expect(request.requestId).not.toBe(fixtureId(241));
});
