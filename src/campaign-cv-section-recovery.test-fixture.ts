import { expect } from 'vitest';
import { draftContext, fixtureId } from './campaign-cv-draft.test-fixture';
import { activateCv, cvControl, flushRestore, openSectionRestoreRoute, sectionRestoreFixture } from './campaign-cv-restore.test-fixture';
import type { OrderPage, OrderRequest, OrderSave, SaveReference } from './campaign-cv-draft';

export function fixture(entry: 'Direct' | 'Agent') {
  const { campaignId: _campaign, ...shared } = draftContext;
  const { before, after, root, target } = sectionRestoreFixture(
    entry === 'Agent' ? { ...shared, pantaContextId: fixtureId(938) } : draftContext);
  const { binding, head } = before;
  const [inventory, training] = head.order;
  const row = (n: number, intent: OrderRequest['intent'], order: OrderRequest['order'],
    outcome: OrderSave['outcome'] = { state: 'pending' }, parent = head.operation): OrderSave => ({
    request: { requestId: fixtureId(n), binding, parent, order, intent }, payloadDigest: 'a'.repeat(64), outcome,
  });
  const restore = row(899, { kind: 'restore_section', target }, after.head.order);
  const omit = row(898, { kind: 'omit_section', target: inventory }, [training]);
  const move = row(897, { kind: 'reorder' }, [training, inventory]);
  const unchanged = (id: number) => row(id, { kind: 'reorder' }, head.order, { state: 'unchanged', revision: head });
  const committed = row(850, { kind: 'omit_section', target }, head.order,
    { state: 'committed', revision: head }, before.previous!.operation);
  const page = (offset: number, rows: OrderSave[] = []): OrderPage => {
    const saves = [...rows, ...Array.from({ length: 12 - rows.length }, (_, i) => unchanged(offset - rows.length - i))];
    return { saves, nextBefore: saves.at(-1)!.request.requestId };
  };
  const stages: OrderRequest[] = [], writes: SaveReference[] = [], checks: SaveReference[] = [], cursors: string[] = [];
  let active = before;
  const observed = (save: OrderSave, current = active.head) => ({ binding, requestId: save.request.requestId,
    observation: 'observed', save, advisory: save.outcome.state === 'pending' ? { head: current, evidence: 'current' } : null });
  const services = {
    check: async (id: string): Promise<unknown> => observed(active.requests.saves.find(save => save.request.requestId === id)!),
    history: async (_cursor: string): Promise<unknown> => { throw 'unavailable'; },
    stage: async (request: OrderRequest): Promise<unknown> => ({ request, payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } }),
    save: async (): Promise<unknown> => { throw 'write_outcome_unknown'; },
    facts: () => root.draft.facts,
    earlier: (id: string): typeof root | null => id === before.review.operation.operationId ? before.review : null,
  };
  const open = async () => openSectionRestoreRoute(entry, root, () => active, async (command, args) => {
    const input = args?.input;
    if (command === 'list_profile_facts') return { facts: services.facts() };
    if (command === 'stage_campaign_cv_order_save') {
      stages.push(input as OrderRequest); return services.stage(input as OrderRequest);
    }
    if (command === 'save_campaign_cv_order') { writes.push(input as SaveReference); return services.save(); }
    if (command === 'check_campaign_cv_order_save') {
      checks.push(input as SaveReference); return services.check((input as SaveReference).requestId);
    }
    if (command === 'read_campaign_cv_save_recovery') {
      const cursor = (input as { before: string }).before;
      cursors.push(cursor); return services.history(cursor);
    }
    throw new Error('Unexpected command ' + command);
  }, id => services.earlier(id));
  return { before, after, root, head, binding, target, inventory, training, restore, omit, move, committed, unchanged, page,
    open, services, observed, stages, writes, checks, cursors, load: (view: typeof before) => { active = view; } };
}

export async function press(host: HTMLElement, key: string) { activateCv(host, key); await flushRestore(); }
export function held(host: HTMLElement, key: string) {
  const control = cvControl(host, key);
  expect(control?.getAttribute('aria-disabled'), key).toBe('true');
  control.click();
}
export const recoveryKey = (row: OrderSave) => 'recover-save-' + row.request.requestId;
