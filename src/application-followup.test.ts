// @vitest-environment jsdom
import { afterEach, expect, test, vi } from 'vitest';
import { mountApp } from './main';
import { createApplicationFollowupAdapter } from './local-application-followup';
import type { GoalAdapter } from './local-goals';

const id = (n: number) => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
const timestamp = '2026-12-01T22:00:00Z';
const approved = {
  attemptId: id(1), previewId: id(2), goalId: id(3), goalTitle: 'Campus internship',
  vacancyId: 'original-campus-listing', packetVersion: id(4), role: 'Data intern',
  source: 'Fictional employer bulletin', destination: 'Owned test destination', destinationId: id(5),
  payloadSha256: 'a'.repeat(64), approvedAt: timestamp, observedAt: timestamp, state: 'sent',
  receipt: {state: 'received', attemptId: id(1), previewId: id(2), destinationId: id(5), receiptId: id(6),
    payloadSha256: 'a'.repeat(64), receivedAt: timestamp},
};
const uncertainty = {...approved, attemptId: id(8), previewId: id(9), packetVersion: id(10),
  goalId: id(13), state: 'unconfirmed', receipt: null};
const blank = {responses: [], reminder: null, reminderRevision: null};
const goalAdapter = {today: async () => ({ok: true, value: null})} as GoalAdapter;
let disposal: (() => void) | null = null;
afterEach(() => {
  disposal?.();
  disposal = null;
  document.body.replaceChildren();
});

function button(label: string) {
  const match = [...document.querySelectorAll('button')].find(item => item.textContent?.trim() === label);
  if (!match) throw new Error('Missing button ' + label);
  return match;
}

function output() {
  return document.querySelector('main')?.textContent ?? '';
}

function mount(call: (command: string, args?: unknown) => Promise<unknown>) {
  const root = document.createElement('div');
  document.body.append(root);
  let next = 30;
  const app = mountApp(root, { adapter: goalAdapter, entrance: false, makeId: () => id(next++),
    applicationFollowupAdapter: createApplicationFollowupAdapter(call as Parameters<typeof createApplicationFollowupAdapter>[0]) });
  disposal = app.dispose;
  button('Applications').click();
}

test('normal Today route distinguishes original packet versions, receipt, and an unavailable reminder read', async () => {
  const call = vi.fn(async (command: string, args?: unknown) => {
    if (command === 'list_application_followup_history') return {applications: [approved, uncertainty], reminders: null};
    if (command === 'get_application_followup') {
      const expected = (args as {input: {attemptId: string; previewId: string}}).input;
      return {...expected, followup: blank};
    }
    throw new Error(command);
  });
  mount(call);
  await vi.waitFor(() => expect(output()).toContain('Reminders are unavailable.'));
  button('Data intern · Campus internship · attempt 2').click();
  await vi.waitFor(() => expect(output()).toContain('No reminder set.'));
  expect(output()).toContain('Delivery is unconfirmed.');
  expect(output()).toContain('Reviewed version' + id(10));
  expect(output()).not.toContain('Submitted version');
  expect(output()).not.toContain(id(6));
  button('Back to applications').click();
  await vi.waitFor(() => expect(button('Data intern · Campus internship · attempt 1')).toBeTruthy());
  button('Data intern · Campus internship · attempt 1').click();
  await vi.waitFor(() => expect(output()).toContain('Submitted version' + id(4)));
  expect(output()).toContain('Fictional employer bulletin');
  expect(output()).toContain('Receipt' + id(6));
  expect(call.mock.calls.map(args => args[0])).toEqual(['list_application_followup_history', 'get_application_followup',
    'list_application_followup_history', 'get_application_followup']);
});

test('one ambiguous response save keeps the note and checks the exact original operation', async () => {
  const note = 'They asked about my availability.';
  let reads = 0;
  let original: unknown;
  const call = vi.fn(async (command: string, args?: unknown) => {
    if (command === 'list_application_followup_history') return {applications: [approved], reminders: {}};
    if (command === 'get_application_followup') {
      reads++;
      return {attemptId: id(1), previewId: id(2), followup: reads === 1 ? blank
        : {...blank, responses: [{operationId: id(30), response: 'reply', note, recordedAt: timestamp}]}};
    }
    if (command === 'save_application_followup') { original = args; throw new Error('response lost'); }
    if (command === 'check_application_followup') {
      expect(args).toEqual(original);
      return {attemptId: id(1), previewId: id(2), operationId: id(30), recordedAt: timestamp};
    }
    throw new Error(command);
  });
  mount(call);
  await vi.waitFor(() => expect(button('Data intern · Campus internship · attempt 1')).toBeTruthy());
  button('Data intern · Campus internship · attempt 1').click();
  await vi.waitFor(() => expect(button('Save response')).toBeTruthy());
  document.querySelector<HTMLTextAreaElement>('#followup-response-note')!.value = note;
  button('Save response').click();
  await vi.waitFor(() => expect(output()).toContain('could not confirm this save'));
  expect(output()).toContain(note);
  button('Check save').click();
  await vi.waitFor(() => expect(output()).toContain('Saved on this device.'));
  expect(output()).toContain(note);
  expect(call.mock.calls.filter(([name]) => name === 'save_application_followup')).toHaveLength(1);
});

test('a later or foreign attempt reply cannot render in the currently selected application', async () => {
  const call = vi.fn(async (command: string) => {
    if (command === 'list_application_followup_history') return {applications: [approved], reminders: {}};
    if (command === 'get_application_followup') return {attemptId: id(8), previewId: id(2),
      followup: {...blank, reminder: {dueOn: '2026-12-20', nextStep: 'Other application'}, reminderRevision: id(30)}};
    throw new Error(command);
  });
  mount(call);
  await vi.waitFor(() => expect(button('Data intern · Campus internship · attempt 1')).toBeTruthy());
  button('Data intern · Campus internship · attempt 1').click();
  await vi.waitFor(() => expect(output()).toContain('Follow-up is unavailable.'));
  expect(output()).not.toContain('Other application');
  expect(output()).toContain('Receipt' + id(6));
});

test('an original receipt with a foreign payload or version cannot be shown as sent', async () => {
  const call = vi.fn(async (command: string) => {
    if (command === 'list_application_followup_history') return {applications: [
      {...approved, receipt: {...approved.receipt, payloadSha256: 'b'.repeat(64)}},
    ], reminders: {}};
    throw new Error(command);
  });
  mount(call);
  await vi.waitFor(() => expect(output()).toContain('The application history is unavailable.'));
  expect(output()).not.toContain('No applications recorded');
  expect(output()).not.toContain(id(6));
});
