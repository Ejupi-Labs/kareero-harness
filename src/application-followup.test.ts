// @vitest-environment jsdom
import { afterEach, expect, test, vi } from 'vitest';
import { mountApp } from './main';
import { createApplicationFollowupAdapter } from './local-application-followup';
import type { GoalAdapter } from './local-goals';

const id = (n: number) => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
const timestamp = '2026-12-01T22:00:00Z';
const noneSent = {applications: [], unreadableGoals: []};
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
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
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
    if (command === 'list_application_followup_history') return {applications: [approved, uncertainty], reminders: null, sent: noneSent};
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
    if (command === 'list_application_followup_history') return {applications: [approved], reminders: {}, sent: noneSent};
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
    if (command === 'list_application_followup_history') return {applications: [approved], reminders: {}, sent: noneSent};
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
    ], reminders: {}, sent: noneSent};
    throw new Error(command);
  });
  mount(call);
  await vi.waitFor(() => expect(output()).toContain('The application history is unavailable.'));
  expect(output()).not.toContain('recorded no application');
  expect(output()).not.toContain(id(6));
});

const destination = 'https://127.0.0.1:18761/applications';
const earlierAttempt = {...uncertainty, destination};
const laterAttempt = {...approved, destination, goalId: earlierAttempt.goalId};
const earlierLabel = 'Data intern · Campus internship · attempt 2';
const openOriginal = 'View original application';
const closeOriginal = 'Close original application';
const original = {
  attemptId: earlierAttempt.attemptId, previewId: earlierAttempt.previewId,
  packetVersion: earlierAttempt.packetVersion, goalId: earlierAttempt.goalId, goalTitle: 'Before renaming',
  role: earlierAttempt.role, vacancyId: earlierAttempt.vacancyId, source: earlierAttempt.source, observedAt: timestamp,
  destination, destinationId: earlierAttempt.destinationId, payloadSha256: earlierAttempt.payloadSha256,
  versionNumber: 2, requiresCheckpoint: false,
  form: { name: 'Private contact', replyAddress: 'unshown@example.invalid', message: 'Please see my work.\n<em>Original</em>' },
  documents: [
    {filename: 'CV.docx', sha256: 'b'.repeat(64), paragraphs: ['Earlier profile', '', 'A'.repeat(600)]},
    {filename: 'Cover letter.docx', sha256: 'c'.repeat(64), paragraphs: ['Earlier letter', 'End of letter']},
  ],
};

function readerCommands(review: () => Promise<unknown>, followupAvailable = true) {
  return vi.fn(async (command: string, args?: unknown) => {
    if (command === 'list_application_followup_history') return {applications: [laterAttempt, earlierAttempt], reminders: {}, sent: noneSent};
    if (command === 'get_application_followup' && followupAvailable) {
      return {...(args as {input: object}).input, followup: blank};
    }
    if (command === 'read_approved_application') return review();
    throw new Error('Private error detail');
  });
}

async function selectEarlier() {
  await vi.waitFor(() => button(earlierLabel));
  button(earlierLabel).click();
  await vi.waitFor(() => expect(output()).toContain('Delivery is unconfirmed.'));
}

function compactViewport() {
  vi.stubGlobal('innerHeight', 480);
  vi.stubGlobal('scrollY', 700);
  return vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
}

test('returning to the second attempt reveals its row, falling back to the button for a tall row', async () => {
  mount(readerCommands(async () => original));
  await selectEarlier();
  await vi.waitFor(() => button('Save response'));
  const scroll = compactViewport();
  const back = button('Back to applications');
  back.focus();
  let tall = false;
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
    if (this.matches('.application-list > li') && this.textContent?.startsWith(earlierLabel)) {
      return new DOMRect(10, 410, 500, tall ? 620 : 130);
    }
    return this.textContent === earlierLabel ? new DOMRect(10, 420, 400, 60) : new DOMRect();
  });
  back.click();
  await vi.waitFor(() => expect(document.activeElement).toBe(button(earlierLabel)));
  expect(scroll.mock.calls).toEqual([[{ top: 770, behavior: 'instant' }]]);
  const attempt = button(earlierLabel);
  attempt.blur();
  tall = true;
  scroll.mockClear();
  attempt.focus();
  expect(scroll.mock.calls).toEqual([[{ top: 710, behavior: 'instant' }]]);
});

test('entering the response note reveals its own label and preserves the draft and selection', async () => {
  mount(readerCommands(async () => original));
  await selectEarlier();
  await vi.waitFor(() => button('Save response'));
  const scroll = compactViewport();
  const note = document.querySelector<HTMLTextAreaElement>('#followup-response-note')!;
  vi.spyOn(note, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, 30, 500, 224));
  vi.spyOn(note.labels[0], 'getBoundingClientRect').mockReturnValue(new DOMRect(10, -26, 500, 48));
  note.value = 'ask';
  note.setSelectionRange(1, 3, 'backward');
  note.focus();
  expect(scroll.mock.calls).toEqual([[{ top: 664, behavior: 'instant' }]]);
  button(openOriginal).click();
  await vi.waitFor(() => expect(output()).toContain('Earlier profile'));
  button(closeOriginal).click();
  scroll.mockClear();
  note.focus();
  expect(document.activeElement).toBe(note);
  expect([note.value, note.selectionStart, note.selectionEnd, note.selectionDirection]).toEqual(['ask', 1, 3, 'backward']);
  note.dispatchEvent(new Event('input', { bubbles: true }));
  window.dispatchEvent(new Event('scroll'));
  await Promise.resolve();
  expect(scroll.mock.calls).toEqual([[{ top: 664, behavior: 'instant' }]]);
});

test('a late read and manual scrolling leave focus alone until the next document summary', async () => {
  let answer!: (value: unknown) => void;
  mount(readerCommands(() => new Promise(resolve => { answer = resolve; })));
  await selectEarlier();
  await vi.waitFor(() => button('Save response'));
  const scroll = compactViewport();
  const bounds = vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
    if (this.id === 'original-application-title') return new DOMRect(10, 300, 400, 80);
    if (this.matches('.application-original > [role="status"]') && this.textContent?.startsWith('Reading')) {
      return new DOMRect(10, 405, 400, 100);
    }
    return new DOMRect();
  });
  button(openOriginal).click();
  expect(scroll.mock.calls).toEqual([[{ top: 735, behavior: 'instant' }]]);
  bounds.mockRestore();
  scroll.mockClear();
  const close = button(closeOriginal);
  const position = vi.spyOn(close, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, 20, 300, 90));
  close.focus();
  position.mockReturnValue(new DOMRect(10, -120, 300, 90));
  window.dispatchEvent(new Event('scroll'));
  answer(original);
  await vi.waitFor(() => expect(output()).toContain('Earlier profile'));
  expect(document.activeElement).toBe(close);
  const [cv, letter] = document.querySelectorAll<HTMLElement>('.application-original summary');
  cv.focus();
  cv.click();
  vi.spyOn(cv, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, -180, 400, 72));
  window.dispatchEvent(new Event('scroll'));
  await Promise.resolve();
  expect(scroll).not.toHaveBeenCalled();
  vi.spyOn(letter, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, 450, 400, 72));
  letter.focus();
  expect(scroll.mock.calls).toEqual([[{ top: 752, behavior: 'instant' }]]);
  scroll.mockClear();
  const body = letter.closest('.application-followup')!;
  disposal?.();
  disposal = null;
  document.body.append(body);
  letter.blur();
  letter.focus();
  expect(scroll).not.toHaveBeenCalled();
});

test('returning to the older application reads exactly its approval and preserves the follow-up draft', async () => {
  const call = readerCommands(async () => original);
  mount(call);
  await selectEarlier();
  await vi.waitFor(() => button('Save response'));
  const note = document.querySelector<HTMLTextAreaElement>('#followup-response-note')!;
  const step = document.querySelector<HTMLInputElement>('#followup-next-step')!;
  const date = document.querySelector<HTMLInputElement>('#followup-due-on')!;
  note.value = 'Ask about availability';
  step.value = 'Prepare the reply';
  date.value = '2027-01-08';
  const opener = button(openOriginal);
  expect(call.mock.calls.map(([name]) => name)).toEqual(['list_application_followup_history', 'get_application_followup']);
  opener.click();
  opener.click();
  expect(document.activeElement?.textContent).toBe('Original application');
  await vi.waitFor(() => expect(output()).toContain('Showing the text saved at approval.'));
  expect(call.mock.calls.slice(2)).toEqual([['read_approved_application', {
    input: {attemptId: id(8), previewId: id(9)},
  }]]);
  const panel = document.querySelector('.application-original')!;
  expect(panel.textContent).toContain(original.form.message);
  expect(panel.querySelector('em')).toBeNull();
  expect(panel.textContent).not.toContain(original.form.name);
  expect(panel.textContent).not.toContain(original.form.replyAddress);
  expect(panel.textContent).toContain('Version 2');
  const files = [...panel.querySelectorAll('details')];
  expect(files.map(node => node.querySelector('summary')?.textContent)).toEqual(['CV.docx', 'Cover letter.docx']);
  files.forEach((file, i) => {
    file.querySelector('summary')!.click();
    expect(file.open).toBe(true);
    expect([...file.querySelectorAll('.application-original-text')].map(p => p.textContent)).toEqual(original.documents[i].paragraphs);
    expect(file.querySelector('code')?.textContent).toBe(original.documents[i].sha256);
  });
  expect(output()).toContain('Delivery is unconfirmed.');
  expect(output()).not.toContain('The destination confirmed');
  button(closeOriginal).click();
  expect(document.activeElement).toBe(opener);
  expect(output()).not.toContain('Earlier profile');
  expect([note, step, date].every(control => control.isConnected)).toBe(true);
  expect([note.value, step.value, date.value]).toEqual(['Ask about availability', 'Prepare the reply', '2027-01-08']);
  expect(call).toHaveBeenCalledTimes(3);

  disposal?.();
  document.body.replaceChildren();
  mount(call);
  await selectEarlier();
  expect(output()).not.toContain('Earlier profile');
  button(openOriginal).click();
  await vi.waitFor(() => expect(output()).toContain('Earlier profile'));
  expect(call.mock.calls.slice(3)).toEqual(call.mock.calls.slice(0, 3));
});

test('a crossed review allows another local read and does not replace a private note or steal focus', async () => {
  let answer!: (value: unknown) => void;
  let reads = 0;
  const call = readerCommands(async () => ++reads === 1 ? {...original, packetVersion: id(4)}
    : new Promise(resolve => { answer = resolve; }));
  mount(call);
  await selectEarlier();
  await vi.waitFor(() => button('Save response'));
  button(openOriginal).click();
  await vi.waitFor(() => expect(output()).toContain('The approved application is unavailable.'));
  expect(output()).not.toContain('Earlier profile');
  const retry = button('Try reading the original again');
  retry.click();
  retry.click();
  const note = document.querySelector<HTMLTextAreaElement>('#followup-response-note')!;
  note.value = 'Still editing';
  note.focus();
  answer({...original, versionNumber: null, form: {...original.form, message: ''},
    documents: original.documents.map(file => ({...file, paragraphs: []}))});
  await vi.waitFor(() => expect(output()).toContain('No message was included.'));
  expect(output()).toContain('No text was recorded.');
  expect(output()).not.toContain('Version null');
  expect(document.activeElement).toBe(note);
  expect(note.value).toBe('Still editing');
  expect(reads).toBe(2);
  expect(call).toHaveBeenCalledTimes(4);
});

test('a follow-up failure leaves the approval readable and its status independent', async () => {
  const call = readerCommands(async () => original, false);
  mount(call);
  await selectEarlier();
  await vi.waitFor(() => expect(output()).toContain('Follow-up is unavailable.'));
  button(openOriginal).click();
  await vi.waitFor(() => expect(output()).toContain('Earlier profile'));
  const restart = 'If it still cannot be read, close Kareero and open it again.';
  expect(output()).not.toContain(restart);
  button('Try reading follow-up again').click();
  await vi.waitFor(() => expect(call).toHaveBeenCalledTimes(4));
  expect(output()).toContain('Earlier profile');
  expect(output()).toContain('Follow-up is unavailable.');
  await vi.waitFor(() => expect(output()).toContain(restart));
  expect(output()).not.toContain('Private error detail');
  expect(call.mock.calls.filter(([name]) => name === 'read_approved_application')).toHaveLength(1);
});

test('the original and follow-up failures have independent retries and make no promises about editing', async () => {
  const call = readerCommands(async () => { throw new Error('Private review failure'); }, false);
  mount(call);
  await selectEarlier();
  button(openOriginal).click();
  await vi.waitFor(() => button('Try reading the original again'));
  expect(button('Try reading follow-up again')).toBeTruthy();
  expect(output()).toContain('The approved application is unavailable.');
  expect(output()).not.toContain('still update');
  expect(output()).not.toContain('Private');
  button(closeOriginal).click();
  expect(button('Try reading follow-up again')).toBeTruthy();
  expect(call).toHaveBeenCalledTimes(3);
});

test('one pending response can settle without retiring an open review or causing another save', async () => {
  let complete!: () => void;
  let saved = false;
  const note = 'I can attend the interview.';
  const recorded = {operationId: id(30), response: 'reply', note, recordedAt: timestamp};
  const call = vi.fn(async (command: string, args?: unknown) => {
    const selection = {attemptId: id(8), previewId: id(9)};
    if (command === 'list_application_followup_history') return {applications: [laterAttempt, earlierAttempt], reminders: {}, sent: noneSent};
    if (command === 'get_application_followup') {
      return {...selection, followup: {...blank, responses: saved ? [recorded] : []}};
    }
    if (command === 'read_approved_application') return original;
    if (command === 'save_application_followup') {
      return new Promise(resolve => {
        complete = () => {
          saved = true;
          resolve({...selection, operationId: id(30), recordedAt: timestamp});
        };
      });
    }
    throw new Error(command);
  });
  mount(call);
  await selectEarlier();
  await vi.waitFor(() => button('Save response'));
  document.querySelector<HTMLTextAreaElement>('#followup-response-note')!.value = note;
  button('Save response').click();
  const pending = button('Check save');
  for (const first of [true, false]) {
    button(openOriginal).click();
    await vi.waitFor(() => expect(output()).toContain('Earlier profile'));
    expect(pending.disabled).toBe(true);
    expect(button('Check save')).toBe(pending);
    expect(output()).toContain(note);
    if (first) button(closeOriginal).click();
  }
  const disclosure = document.querySelector('.application-original summary') as HTMLElement;
  disclosure.focus();
  disclosure.click();
  complete();
  await vi.waitFor(() => expect(output()).toContain('Saved on this device.'));
  expect(document.activeElement).toBe(disclosure);
  expect(disclosure.closest('details')?.open).toBe(true);
  expect(output()).toContain('Earlier profile');
  expect(output()).toContain(note);
  expect(call.mock.calls.filter(([name]) => name === 'save_application_followup')).toEqual([
    ['save_application_followup', {input: {attemptId: id(8), previewId: id(9),
      request: {attemptId: id(8), operationId: id(30), change: {kind: 'record_response', response: 'reply', note}}}}],
  ]);
  expect(call.mock.calls.map(([name]) => name)).toEqual([
    'list_application_followup_history', 'get_application_followup', 'save_application_followup',
    'read_approved_application', 'read_approved_application', 'get_application_followup',
  ]);
});

test.each(['close', 'back', 'dispose'])('a late approval cannot cross a %s boundary', async action => {
  let answer!: (value: unknown) => void;
  const call = readerCommands(async () => new Promise(resolve => { answer = resolve; }));
  mount(call);
  await selectEarlier();
  button(openOriginal).click();
  expect(output()).toContain('Reading the approved application');
  if (action === 'back') {
    button('Back to applications').click();
    await vi.waitFor(() => button('Data intern · Campus internship · attempt 1'));
    button('Data intern · Campus internship · attempt 1').click();
    await vi.waitFor(() => expect(output()).toContain('The destination confirmed this application.'));
  } else if (action === 'close') {
    button(closeOriginal).click();
    const previous = answer;
    button(openOriginal).click();
    answer = previous;
  } else disposal?.();
  answer(original);
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(output()).not.toContain('Earlier profile');
  expect(output()).not.toContain('The approved application is unavailable.');
  if (action === 'close') expect(output()).toContain('Reading the approved application');
});

test('a refused save puts its words back after the application was left and reopened', async () => {
  let refuse: (reason: string) => void = () => {};
  const call = vi.fn(async (command: string) => {
    if (command === 'list_application_followup_history') return {applications: [approved], reminders: {}, sent: noneSent};
    if (command === 'get_application_followup') return {attemptId: id(1), previewId: id(2), followup: blank};
    if (command === 'save_application_followup') return new Promise((_, reject) => { refuse = reject; });
    throw new Error(command);
  });
  mount(call);
  const open = async () => {
    await vi.waitFor(() => expect(button('Data intern · Campus internship · attempt 1')).toBeTruthy());
    button('Data intern · Campus internship · attempt 1').click();
  };
  const note = () => document.querySelector<HTMLTextAreaElement>('#followup-response-note');
  await open();
  await vi.waitFor(() => expect(note()).toBeTruthy());
  note()!.value = 'Kept after a refusal.';
  note()!.dispatchEvent(new Event('input', {bubbles: true}));
  button('Save response').click();
  button('Back to applications').click();
  await open();
  await vi.waitFor(() => expect(button('Check save')).toBeTruthy());
  refuse('invalid_input');
  await vi.waitFor(() => expect(note()?.value).toBe('Kept after a refusal.'));
});
