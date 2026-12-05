// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createNativeHistoryDraftStaging } from './native-history-draft-staging';
const id = (n: number) => `123e4567-e89b-42d3-a456-${n.toString(16).padStart(12, '0')}`;
const draft = { operationId: id(1), fileVersionId: id(2), filename: 'synthetic.json', contentDigest: 'a'.repeat(64), mappingDigest: 'b'.repeat(64), accepted: 2, reported: 1, uncertain: 1, unknown: 0, reviewRequired: 0, applications: 1, contacts: 1, unknownKind: 0, reviewKind: 0, state: 'draft_only' };
const review = { version: 1, status: 'review', draftId: id(1), fileVersionId: id(2), contentDigest: draft.contentDigest, mappingDigest: draft.mappingDigest, previewToken: id(3), expiresAt: 1900000000, rows: [ { rowId: 'c'.repeat(64), recordKind: 'application', outcome: 'uncertain', stagedState: 'uncertain' }, { rowId: 'd'.repeat(64), recordKind: 'contact', outcome: 'reported', stagedState: 'contact' } ] };
const receipt = { version: 1, status: 'staged', draftId: id(1), operationId: id(1), fileVersionId: id(2), contentDigest: draft.contentDigest, mappingDigest: draft.mappingDigest, accepted: 2, contacts: 1, identifiableApplications: 1, reviewRequired: 0 };
const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
afterEach(() => document.body.replaceChildren());

describe('native saved history adapter', () => {
  it('uses the exact review token and cold status without a second stage', async () => {
    let saved = false;
    const call = vi.fn(async (command: string, args: Record<string, unknown>) => {
      if (command === 'list_history_drafts') return { drafts: [draft], nextBefore: null };
      const input = args.input as { action: string };
      if (command !== 'manage_history_draft') throw new Error('unexpected command');
      if (input.action === 'status') return saved ? receipt : { version: 1, status: 'draft_only', draftId: id(1) };
      if (input.action === 'review') return review;
      if (input.action === 'stage') { saved = true; return receipt; }
      throw new Error('unexpected action');
    });
    const root = document.createElement('main'); document.body.append(root); const controller = createNativeHistoryDraftStaging({ call }); controller.mount(root); await flush();
    expect(call).toHaveBeenCalledTimes(1); root.querySelector<HTMLButtonElement>(`[data-history-draft-focus="open-${id(1)}"]`)!.click(); await flush();
    root.querySelector<HTMLButtonElement>('[data-history-draft-focus="review"]')!.click(); await flush();
    root.querySelector<HTMLButtonElement>('[data-history-draft-focus="stage"]')!.click(); await flush();
    expect(call).toHaveBeenCalledWith('manage_history_draft', { input: { version: 1, draftId: id(1), action: 'stage', previewToken: id(3) } });
    expect(root.textContent).toContain('1 application with an identifiable publication is available');
    controller.dispose(); const reopened = createNativeHistoryDraftStaging({ call }); reopened.mount(root); await flush(); root.querySelector<HTMLButtonElement>(`[data-history-draft-focus="open-${id(1)}"]`)!.click(); await flush();
    expect(root.textContent).toContain('2 records registered'); expect(call.mock.calls.filter(([, args]) => (args.input as { action?: string }).action === 'stage')).toHaveLength(1);
    reopened.dispose();
  });
  it('does not promote a receipt belonging to another draft', async () => {
    const call = vi.fn(async (command: string) => command === 'list_history_drafts' ? { drafts: [draft], nextBefore: null } : { ...receipt, draftId: id(99) });
    const root = document.createElement('main'); document.body.append(root); const controller = createNativeHistoryDraftStaging({ call }); controller.mount(root); await flush();
    root.querySelector<HTMLButtonElement>(`[data-history-draft-focus="open-${id(1)}"]`)!.click(); await flush(); expect(root.textContent).not.toContain('records registered from this mapping'); controller.dispose();
  });
});
