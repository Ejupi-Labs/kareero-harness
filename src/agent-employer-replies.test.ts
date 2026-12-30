// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createReplyPanel, type ReplyPanelState } from './agent-employer-replies';
import { localDay } from './calendar-days';
import type { EmployerReply, ReplyDraft } from './employer-reply';
import type { AgentApplication } from './local-agent-session';

const goalId = '123e4567-e89b-42d3-a456-426614174000';
const applicationId = '123e4567-e89b-42d3-a456-426614174003';
const otherApplicationId = '123e4567-e89b-42d3-a456-426614174004';
const firstRequest = '123e4567-e89b-42d3-a456-426614174005';
const secondRequest = '123e4567-e89b-42d3-a456-426614174006';
const at = '2026-11-29T13:40:00.123456Z';

function application(id = applicationId): AgentApplication {
  return {
    id, status: 'sent', reviewDigest: 'a'.repeat(64),
    review: {
      accountId: 'example-account', accountLabel: 'person@example.org', accountGeneration: 'example-generation',
      recipient: 'recruitment@example.org', subject: 'Application for placement', body: 'Synthetic application',
      vacancyId: 'saved-10', vacancyTitle: 'Research placement', postingIdentity: 'example-posting',
      packetOperationId: '123e4567-e89b-42d3-a456-426614174007', packetVersion: 2,
      attachments: [{ name: 'CV.docx', sha256: 'b'.repeat(64), bytes: 42 }],
    },
    mandateId: null, followup: null,
    receipt: { attemptId: '123e4567-e89b-42d3-a456-426614174008', providerRef: 'provider-acceptance-10', settledAt: at },
  };
}

function report(fields: ReplyDraft, requestId = firstRequest, revision = 2): EmployerReply {
  const item = application();
  return {
    ...fields, goalId, requestId, revision, applicationId: item.id, reviewDigest: item.reviewDigest,
    ...item.receipt!, recordedAt: at,
  };
}

const empty: ReplyPanelState = { reports: [], phase: 'idle', message: '', busy: false, canRetry: false };
function setup(item = application(), state = empty) {
  const actions = { save: vi.fn<(draft: ReplyDraft) => void>(), check: vi.fn(), retry: vi.fn() };
  const panel = createReplyPanel(document, item, actions);
  document.body.append(panel.element);
  panel.update(state);
  const control = <T extends HTMLElement>(name: string) =>
    panel.element.querySelector<T>('[data-agent-focus="reply-' + name + '-' + item.id + '"]')!;
  return {
    ...panel, actions, control,
    record: control<HTMLButtonElement>('open'), response: control<HTMLSelectElement>('type'),
    received: control<HTMLInputElement>('received'), note: control<HTMLTextAreaElement>('note'),
    save: control<HTMLButtonElement>('save'), cancel: control<HTMLButtonElement>('cancel'),
    check: control<HTMLButtonElement>('check'), retry: control<HTMLButtonElement>('retry'),
  };
}

function edit(field: HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement, value: string) {
  field.value = value;
  field.dispatchEvent(new Event('input', { bubbles: true }));
  field.dispatchEvent(new Event('change', { bubbles: true }));
}

function stateOf(panel: ReturnType<typeof setup>, state: Partial<ReplyPanelState>) {
  panel.update({ ...empty, ...state });
}

// The received day is limited by today, so today is fixed here.
beforeEach(() => { vi.useFakeTimers({ toFake: ['Date'] }); vi.setSystemTime(new Date(2026, 11, 29, 0, 30)); });
afterEach(() => { vi.useRealTimers(); document.body.replaceChildren(); });

describe('employer reply panel on a confirmed application', () => {
  it('names the form and context, requires a deliberate type, and allows cancellation', () => {
    const panel = setup();
    expect(panel.record.textContent).toBe('Record an employer reply');
    expect(panel.record.getAttribute('aria-expanded')).toBe('false');
    panel.record.click();
    expect(panel.record.getAttribute('aria-expanded')).toBe('true');
    expect(document.activeElement).toBe(panel.response);
    expect(panel.response.labels?.[0].textContent).toBe('Response type');
    expect(panel.received.labels?.[0].textContent).toBe('Received on (optional)');
    expect(panel.note.labels?.[0].textContent).toBe('Local note (optional)');
    expect(panel.element.textContent).toContain(application().review.vacancyTitle);
    expect(panel.element.textContent).toContain(application().review.recipient);
    expect(panel.element.textContent).toContain(application().review.accountLabel);
    expect(panel.element.textContent).toContain(application().receipt!.providerRef);
    expect(Array.from(panel.response.options).map(option => [option.value, option.text])).toEqual([
      ['', 'Choose a response'], ['reply', 'Reply'], ['interview', 'Interview invitation'],
      ['offer', 'Offer'], ['rejection', 'Rejection'],
    ]);
    panel.save.click();
    expect(panel.actions.save).not.toHaveBeenCalled();
    edit(panel.response, 'reply');
    edit(panel.note, 'I have a draft.');
    for (const button of [panel.save, panel.cancel]) expect(button.disabled).toBe(false);
    panel.cancel.click();
    expect(panel.actions.save).not.toHaveBeenCalled();
    expect(panel.record.getAttribute('aria-expanded')).toBe('false');
    expect(document.activeElement).toBe(panel.record);
    panel.record.click();
    expect(panel.response.value).toBe('');
    expect(panel.note.value).toBe('');
  });

  it('keeps unavailable history distinct from empty without blocking composition', () => {
    const panel = setup(application(), { ...empty, reports: null });
    expect(panel.element.textContent).toMatch(/history is unavailable/i);
    expect(panel.element.textContent).not.toContain('No employer replies recorded.');
    panel.record.click();
    edit(panel.response, 'offer');
    edit(panel.note, 'Preserved until history is available');
    panel.save.click();
    expect(panel.actions.save).not.toHaveBeenCalled();
    stateOf(panel, { reports: [] });
    expect(panel.element.textContent).toContain('No employer replies recorded.');
    panel.save.click();
    expect(panel.actions.save).toHaveBeenCalledOnce();
    expect(panel.actions.save).toHaveBeenCalledWith({
      response: 'offer', receivedOn: null, note: 'Preserved until history is available',
    });
  });

  it('displays two intentionally separate reports newest first with separate dates and literal text', () => {
    const fields = { response: 'interview', receivedOn: '2024-02-29', note: '<script>literal text</script>\nSecond line' } as const;
    const first = report({ response: 'reply', receivedOn: null, note: '' });
    const later = report(fields, secondRequest, 7);
    const duplicate = report(fields, '123e4567-e89b-42d3-a456-426614174009', 8);
    const panel = setup(application(), { ...empty, reports: [first, later, duplicate] });
    expect(panel.element.textContent).toContain('Reported by you');
    const entries = Array.from(panel.element.querySelectorAll('ol li'));
    expect(entries).toHaveLength(3);
    expect(entries.slice(0, 2).map(entry => entry.textContent)).toEqual([
      expect.stringContaining('Interview invitation'), expect.stringContaining('Interview invitation'),
    ]);
    expect(entries[0].textContent).toContain(fields.note);
    expect(entries[0].querySelector('script')).toBeNull();
    expect(entries[0].querySelector('time[datetime="2024-02-29"]')).not.toBeNull();
    expect(entries[0].querySelector('time[datetime="' + at + '"]')).not.toBeNull();
    expect(entries[2].textContent).toMatch(/Unknown/);
    expect(entries[2].textContent).toContain('Reply');
  });

  it('accepts a received day from the day of acceptance through the local today and says why not', () => {
    const panel = setup();
    panel.record.click();
    edit(panel.response, 'reply');
    const error = () => document.getElementById(panel.received.getAttribute('aria-describedby')!)!.textContent;
    const sentDay = localDay(new Date(at));
    expect(panel.received.min).toBe(sentDay);
    expect(panel.received.max).toBe('2026-12-29');
    for (const [day, message] of [['2026-11-27', `The application was accepted on ${sentDay}. Enter that day or a later one.`],
      ['2026-12-30', 'Enter today or an earlier date.']]) {
      edit(panel.received, day);
      expect(error()).toBe(message);
      expect(panel.received.getAttribute('aria-invalid')).toBe('true');
      panel.save.click();
      expect(panel.actions.save).not.toHaveBeenCalled();
    }
    edit(panel.received, '2026-12-29');
    expect(error()).toBe('');
    panel.save.click();
    expect(panel.actions.save).toHaveBeenCalledWith({ response: 'reply', receivedOn: '2026-12-29', note: '' });
  });

  it('validates canonical optional notes by Unicode scalar count and real calendar dates', () => {
    const panel = setup();
    panel.record.click();
    edit(panel.response, 'interview');
    edit(panel.received, '2026-12-01');
    edit(panel.note, '😀'.repeat(2001));
    panel.save.click();
    expect(panel.actions.save).not.toHaveBeenCalled();
    edit(panel.note, 'Invalid\u007f control');
    panel.save.click();
    expect(panel.actions.save).not.toHaveBeenCalled();
    edit(panel.note, 'Invalid\ud800 surrogate');
    panel.save.click();
    expect(panel.actions.save).not.toHaveBeenCalled();
    edit(panel.note, '  ' + '😀'.repeat(1996) + '\n\tOk  ');
    panel.save.click();
    expect(panel.actions.save).toHaveBeenCalledWith({
      response: 'interview', receivedOn: '2026-12-01', note: '😀'.repeat(1996) + '\n\tOk',
    });
  });

  it('blocks repeated activation and requires an explicit passive check or retry after uncertainty', () => {
    const panel = setup();
    panel.record.click();
    edit(panel.response, 'rejection');
    panel.save.click();
    panel.save.click();
    expect(panel.actions.save).toHaveBeenCalledOnce();
    stateOf(panel, { phase: 'saving', busy: true, message: 'Saving reply…' });
    panel.save.click();
    stateOf(panel, { phase: 'unconfirmed', message: 'Save unconfirmed', canRetry: false });
    expect(panel.element.querySelector('[role="status"]')?.textContent).toBe('Save unconfirmed');
    panel.retry.click();
    panel.save.click();
    expect(panel.actions.retry).not.toHaveBeenCalled();
    expect(panel.actions.save).toHaveBeenCalledOnce();
    panel.check.click();
    panel.check.click();
    expect(panel.actions.check).toHaveBeenCalledOnce();
    stateOf(panel, { phase: 'unconfirmed', message: 'This report is not confirmed.', canRetry: true });
    panel.retry.click();
    panel.retry.click();
    expect(panel.actions.retry).toHaveBeenCalledOnce();
    expect(panel.actions.save).toHaveBeenCalledOnce();
  });

  it('clears only the unchanged submitted draft on exact evidence and leaves later edits and selection intact', () => {
    const panel = setup();
    const other = setup(application(otherApplicationId));
    panel.record.click();
    edit(panel.response, 'reply');
    edit(panel.note, 'First note');
    panel.save.click();
    const first = report({ response: 'reply', receivedOn: null, note: 'First note' });
    stateOf(panel, { phase: 'saving', busy: true });
    other.record.click();
    edit(other.response, 'offer');
    edit(other.note, 'Other application');
    other.note.focus();
    other.note.setSelectionRange(0, 5);
    stateOf(panel, { phase: 'saved', reports: [first], confirmedId: firstRequest, message: 'Reply saved.' });
    expect(panel.note.value).toBe('');
    expect(panel.response.value).toBe('');
    expect(document.activeElement).toBe(other.note);
    expect(other.note.selectionEnd).toBe(5);
    expect(other.note.value).toBe('Other application');
    panel.record.click();
    edit(panel.response, 'reply');
    edit(panel.note, 'Second note');
    panel.save.click();
    expect(panel.element.querySelector('[role="status"]')?.textContent).toBe('Saving reply…');
    stateOf(panel, { phase: 'saving', busy: true, reports: [first], confirmedId: firstRequest });
    edit(panel.response, 'offer');
    edit(panel.note, 'Later edit');
    panel.note.focus();
    panel.note.setSelectionRange(1, 4);
    const second = report({ response: 'reply', receivedOn: null, note: 'Second note' }, secondRequest, 3);
    stateOf(panel, { phase: 'saved', reports: [first, second], confirmedId: secondRequest });
    expect(panel.note.value).toBe('Later edit');
    expect(panel.response.value).toBe('offer');
    expect(panel.note.selectionStart).toBe(1);
    expect(panel.note.selectionEnd).toBe(4);
    expect(document.activeElement).toBe(panel.note);
    expect(other.note.value).toBe('Other application');
    const keys = Array.from(document.querySelectorAll<HTMLElement>('[data-agent-focus]')).map(node => node.dataset.agentFocus);
    expect(new Set(keys).size).toBe(keys.length);
  });

  it('keeps the submitted draft if confirmation lacks the exact verified history row', () => {
    const panel = setup();
    panel.record.click();
    edit(panel.response, 'reply');
    edit(panel.note, 'Not yet verified');
    panel.save.click();
    stateOf(panel, { phase: 'saving', busy: true });
    const unrelated = report({ response: 'reply', receivedOn: null, note: 'Someone else' });
    stateOf(panel, { phase: 'saved', reports: [unrelated], confirmedId: firstRequest });
    expect(panel.note.value).toBe('Not yet verified');
    expect(panel.response.value).toBe('reply');
  });

  it('protects unsaved values until deliberate cancel without trapping an unresolved write', () => {
    const panel = setup();
    expect(panel.hasDraft()).toBe(false);
    panel.record.click();
    expect(panel.hasDraft()).toBe(false);
    edit(panel.note, 'Draft to protect on Back');
    expect(panel.hasDraft()).toBe(true);
    panel.cancel.click();
    expect(panel.hasDraft()).toBe(false);
    panel.record.click();
    edit(panel.response, 'offer');
    panel.save.click();
    stateOf(panel, { phase: 'unconfirmed', message: 'Save unconfirmed', canRetry: true });
    expect(panel.hasDraft()).toBe(true);
    expect(panel.element.textContent).toContain('Cancel clears this form');
    panel.cancel.click();
    expect(panel.hasDraft()).toBe(false);
    expect(panel.note.value).toBe('');
    expect(panel.response.value).toBe('');
    expect(panel.actions.save).toHaveBeenCalledOnce();
    panel.check.click();
    expect(panel.actions.check).toHaveBeenCalledOnce();
    panel.record.click();
    expect(panel.hasDraft()).toBe(false);
    edit(panel.response, 'reply');
    expect(panel.hasDraft()).toBe(true);
    panel.save.click();
    expect(panel.actions.save).toHaveBeenCalledOnce();
  });

  it('guards repeating Enter on action buttons and permits a later deliberate Save after refusal', () => {
    const panel = setup();
    panel.record.click();
    edit(panel.response, 'offer');
    const heldKey = new KeyboardEvent('keydown', { key: 'Enter', repeat: true, bubbles: true, cancelable: true });
    panel.save.dispatchEvent(heldKey);
    expect(heldKey.defaultPrevented).toBe(true);
    panel.save.click();
    stateOf(panel, { phase: 'refused', message: 'Reply could not be saved.' });
    expect(panel.response.value).toBe('offer');
    panel.save.click();
    expect(panel.actions.save).toHaveBeenCalledTimes(2);
  });
});
