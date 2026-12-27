import { describe, expect, it } from 'vitest';
import { literal } from './writing-command-wire.test-fixture';
import { readWritingChange, readWritingCommandReply, writingRevisionIdentity } from './writing-preference-command-reply';

describe('writing preference command replies', () => {
  it('keeps canonical unsigned revision identities lossless', () => {
    const direction = '30000000-0000-4000-8000-000000000001';
    expect(writingRevisionIdentity(`${direction}:18446744073709551615`)).toEqual({ direction, ordinal: (1n << 64n) - 1n });
    for (const ordinal of ['0', '01', '-1', '+1', '1e2', '18446744073709551616', '1 ']) {
      expect(writingRevisionIdentity(`${direction}:${ordinal}`)).toBeNull();
    }
    expect(writingRevisionIdentity('00000000-0000-0000-0000-000000000000:1')).toBeNull();
  });

  it.each([
    'document', 'document_unavailable', 'open_genesis', 'open_pending_first_save', 'open_confirmed',
    'open_withdrawn', 'open_conflict', 'open_unavailable', 'current', 'current_unavailable',
    'source_confirmed', 'source_withdrawn', 'source_lossless_revision', 'source_unavailable',
    'commit_create', 'commit_withdraw', 'commit_add_after_withdrawal', 'commit_unconfirmed', 'commit_conflict',
    'commit_unavailable', 'check_unconfirmed', 'check_conflict', 'check_unavailable',
    'check_original_after_withdrawal', 'check_original_after_add', 'check_not_found',
    'retire_attempt', 'retire_attempt_unavailable', 'retire_visit', 'retire_visit_unavailable',
  ])('accepts the exact shared exchange %s', name => {
    const { request, reply } = literal(name);
    expect(readWritingCommandReply(request, reply)).toMatchObject({ action: reply.action, kind: reply.kind });
  });

  it('preserves the original UTC timestamp and rejects normalized impossible dates', () => {
    const { request, reply } = literal('source_confirmed');
    const revision = reply.revision as Record<string, unknown>;
    const exact = '2024-02-29T23:59:59.123456789Z';
    expect(readWritingCommandReply(request, { ...reply, revision: { ...revision, confirmedAt: exact } })).toMatchObject({ revision: { confirmedAt: exact } });
    for (const invalid of ['2025-02-29T00:00:00Z', '2026-04-31T23:59:59Z', '2026-01-02T24:00:00Z', '2026-01-02T00:00:00+00:00']) {
      expect(readWritingCommandReply(request, { ...reply, revision: { ...revision, confirmedAt: invalid } })).toBeNull();
    }
  });

  it('requires ordered immutable source references and an explicit nullable recent change', () => {
    const { request, reply } = literal('current');
    const snapshot = reply.snapshot as { current: unknown; previous: unknown[]; pending: unknown; recentChange: unknown };
    expect(readWritingCommandReply(request, { ...reply, snapshot: { ...snapshot, previous: [...snapshot.previous].reverse() } })).toBeNull();
    expect(readWritingCommandReply(request, { ...reply, snapshot: { ...snapshot, previous: [snapshot.previous[0], snapshot.previous[0]] } })).toBeNull();
    expect(readWritingCommandReply(request, { ...reply, snapshot: { ...snapshot, pending: snapshot.recentChange } })).toBeNull();
    const { recentChange: _omitted, ...incomplete } = snapshot;
    expect(readWritingCommandReply(request, { ...reply, snapshot: incomplete })).toBeNull();
  });

  describe.each(['open_withdrawn', 'current'] as const)('withdrawal wording in %s', name => {
    const changed = 'A different direction.';

    it('rejects altered current withdrawal wording even with unchanged metadata and recent change', () => {
      const { request, reply } = literal(name);
      const snapshot = literal('open_withdrawn').reply.snapshot as { current: Record<string, unknown> };
      expect(readWritingCommandReply(request, { ...reply, snapshot })).toMatchObject({ kind: 'available' });
      expect(readWritingCommandReply(request, { ...reply, snapshot: { ...snapshot, current: { ...snapshot.current, text: changed } } })).toBeNull();
    });

    it.each(['pending', 'recentChange'] as const)('rejects changed wording for a %s withdrawal with an exact known withdrawn successor', field => {
      const { request, reply } = literal(name);
      const snapshot = literal('open_withdrawn').reply.snapshot as { recentChange: Record<string, unknown> };
      const change = field === 'pending'
        ? { ...snapshot.recentChange, operation: '20000000-0000-4000-8000-000000000004' }
        : snapshot.recentChange;
      const linked = { ...snapshot, pending: null, recentChange: null, [field]: change };
      expect(readWritingCommandReply(request, { ...reply, snapshot: linked })).toMatchObject({ kind: 'available' });
      expect(readWritingCommandReply(request, { ...reply, snapshot: { ...linked, [field]: { ...change, text: changed } } })).toBeNull();
    });
  });

  it('rejects a withdrawn current revision that contradicts the exact predecessor returned by historical Check', () => {
    const { request, reply } = literal('check_original_after_withdrawal');
    const snapshot = reply.snapshot as { current: Record<string, unknown>; recentChange: Record<string, unknown> };
    const text = 'Altered wording agreed on by neither original operation nor original receipt.';
    expect(readWritingCommandReply(request, reply)).toMatchObject({ kind: 'settled' });
    expect(readWritingCommandReply(request, { ...reply, snapshot: {
      ...snapshot, current: { ...snapshot.current, text }, recentChange: { ...snapshot.recentChange, text },
    } })).toBeNull();
  });

  it.each(['pending', 'recentChange'] as const)('rejects a %s withdrawal that contradicts its historical successor returned by Check', field => {
    const { request, reply } = literal('check_original_after_add');
    const snapshot = reply.snapshot as Record<string, unknown>;
    const target = request.target;
    if (target.action !== 'check') throw new Error('Expected the historical withdrawal check');
    const change = { ...target.change, operation: '20000000-0000-4000-8000-000000000004' };
    const linked = { ...snapshot, pending: null, recentChange: null, [field]: change };
    expect(readWritingCommandReply(request, { ...reply, snapshot: linked })).toMatchObject({ kind: 'settled' });
    expect(readWritingCommandReply(request, { ...reply, snapshot: { ...linked, [field]: { ...change, text: 'Different words.' } } })).toBeNull();
  });

  it.each(['pending', 'recentChange'] as const)('permits a %s losing change with different wording when the next revision is a confirmed edit or Add', field => {
    const { request, reply } = literal('open_withdrawn');
    const snapshot = reply.snapshot as { current: Record<string, unknown>; recentChange: Record<string, unknown> };
    const losingWithdrawal = snapshot.recentChange;
    const revised = { ...snapshot, current: { ...snapshot.current, state: 'current', text: 'The competing edit.' },
      pending: null, recentChange: null, [field]: losingWithdrawal };
    expect(readWritingCommandReply(request, { ...reply, snapshot: revised })).toMatchObject({ kind: 'available' });

    const added = literal('current').reply.snapshot as { recentChange: Record<string, unknown> };
    const losingAdd = { ...added.recentChange, operation: '20000000-0000-4000-8000-000000000004', text: 'The losing proposed wording.' };
    expect(readWritingCommandReply(request, { ...reply, snapshot: { ...added, pending: null, recentChange: null, [field]: losingAdd } }))
      .toMatchObject({ kind: 'available' });
    expect(readWritingCommandReply(request, { ...reply, snapshot: { ...added, pending: null, recentChange: null, [field]: losingWithdrawal } }))
      .toMatchObject({ kind: 'available' });
  });

  it.each(['commit_unavailable', 'check_unavailable'])('rejects the altered change or foreign reply identity in %s', name => {
    const { request, reply } = literal(name);
    const change = reply.change as Record<string, unknown>;
    const otherId = '90000000-0000-4000-8000-000000000001';
    expect(readWritingCommandReply(request, reply)).toMatchObject({ kind: 'unavailable' });
    for (const patch of [{ operation: otherId }, { text: 'Different words.' }]) {
      expect(readWritingCommandReply(request, { ...reply, change: { ...change, ...patch } })).toBeNull();
    }
    for (const patch of [{ requestId: otherId }, { document: otherId }, { visit: otherId }, { version: 2 }, { action: 'current' }]) {
      expect(readWritingCommandReply(request, { ...reply, ...patch })).toBeNull();
    }
  });

  it('rejects a receipt that changes the native direction identity or ordinal', () => {
    const { request, reply } = literal('commit_add_after_withdrawal');
    const receipt = reply.receipt as { change: unknown; revision: Record<string, unknown> };
    const snapshot = reply.snapshot as Record<string, unknown>;
    const reuseWithdrawnDirection = { ...receipt.revision, id: '30000000-0000-4000-8000-000000000001:3' };
    expect(readWritingCommandReply(request, { ...reply, receipt: { ...receipt, revision: reuseWithdrawnDirection }, snapshot: { ...snapshot, current: reuseWithdrawnDirection } })).toBeNull();
    const skippedRevision = { ...receipt.revision, id: '30000000-0000-4000-8000-000000000002:4' };
    expect(readWritingCommandReply(request, { ...reply, receipt: { ...receipt, revision: skippedRevision }, snapshot: { ...snapshot, current: skippedRevision } })).toBeNull();
  });

  it('does not silently normalize an invalid original change', () => {
    const target = literal('commit_create').request.target;
    if (target.action !== 'commit') throw new Error('Expected synthetic commit');
    const change = target.change;
    expect(readWritingChange({ ...change, text: ' Words\nwith meaning. ' })).toMatchObject({ text: ' Words\nwith meaning. ' });
    for (const patch of [{ text: '\ud800' }, { text: 'word\tword' }, { text: '𐐷'.repeat(2001) }, { languages: ['fr-CH', 'it'] }, { base: '30000000-0000-4000-8000-000000000001:1' }]) {
      expect(readWritingChange({ ...change, ...patch })).toBeNull();
    }
  });
});
