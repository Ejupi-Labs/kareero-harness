// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createCareerProfile } from './career-profile';
import { createContactDetailsAdapter, createContactDetailsPage, refusedField, type ContactDetails, type ContactDetailsAdapter, type ContactDetailsResult, type SavedContactDetails } from './contact-details';

const ids = ['123e4567-e89b-42d3-a456-426614174000', '123e4567-e89b-42d3-a456-426614174001', '123e4567-e89b-42d3-a456-426614174002'];
const earlier = '123e4567-e89b-42d3-a456-426614174009';
const details = (over: Partial<ContactDetails> = {}): ContactDetails => ({ name: '', email: '', phone: '', place: '', lines: [], ...over });
const saved = (over: Partial<ContactDetails> = {}, revision = earlier): SavedContactDetails => ({ state: 'saved', revision, details: details(over) });
const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
const deferred = <T>() => { let resolve!: (value: T) => void; const promise = new Promise<T>(r => { resolve = r; }); return { promise, resolve }; };

let host: HTMLElement;
let page: ReturnType<typeof createContactDetailsPage>;
const field = (name: string) => host.querySelector<HTMLInputElement>('#contact-' + name)!;
function type(name: string, value: string) { field(name).value = value; field(name).dispatchEvent(new Event('input', { bubbles: true })); }
const button = (text: string) => Array.from(host.querySelectorAll('button')).find(b => b.textContent === text)!;
const focused = () => (document.activeElement as HTMLElement).dataset.contactFocus;
async function press(text: string) { button(text).focus(); button(text).click(); await flush(); }

const onDiscard = vi.fn();
function open(first: SavedContactDetails | null = { state: 'none' }, deadlineMs = 1000) {
  const read = vi.fn<ContactDetailsAdapter['read']>().mockResolvedValue(first);
  const save = vi.fn<ContactDetailsAdapter['save']>(async input => ({ outcome: 'saved', revision: input.requestId,
    details: { ...input.details, lines: input.details.lines.filter(Boolean) } }));
  const announce = vi.fn();
  let next = 0;
  page = createContactDetailsPage({ adapter: { read, save }, makeId: () => ids[next++], deadlineMs, onBack: vi.fn(), onDiscard, announce });
  page.mount(host);
  return { read, save, announce };
}
const leaveAndReturn = async () => { page.unmount(); host.replaceChildren(); page.mount(host); await flush(); };

beforeEach(() => { host = document.createElement('div'); document.body.append(host); });
afterEach(() => { page?.unmount(); document.body.replaceChildren(); vi.useRealTimers(); onDiscard.mockReset(); });

describe('contact details page', () => {
  it('fills nothing in by itself and says what the details are for', async () => {
    const v = open();
    expect(host.textContent).toContain('Reading your contact details');
    await flush();
    expect([...host.querySelectorAll('input')].map(input => input.value)).toEqual(['', '', '', '', '', '', '']);
    expect(host.textContent).toContain('Your name and the ways an employer can reach you stay on this device.');
    expect(host.textContent).toContain('Kareero puts them on the CVs and letters it prepares from now on, so they go with each one you send. A field you leave empty is left off.');
    expect(focused()).toBe('heading');
    expect(page.unsaved()).toBe(false);
    expect(v.save).not.toHaveBeenCalled();
  });

  it('saves every field as typed, changes it and clears it', async () => {
    const v = open();
    await flush();
    const typed = { name: 'نور <الهدى> & "Co"', email: 'noor@example.invalid', phone: '+00 000', place: 'Example Harbour',
      line1: 'می‌نا', line2: '林小雨', line3: 'Zoë' };
    for (const [name, value] of Object.entries(typed)) type(name, value);
    expect(page.unsaved()).toBe(true);
    await press('Save contact details');
    expect(v.save).toHaveBeenLastCalledWith({ requestId: ids[0], replaces: null,
      details: { name: typed.name, email: typed.email, phone: typed.phone, place: typed.place, lines: [typed.line1, typed.line2, typed.line3] } });
    for (const [name, value] of Object.entries(typed)) expect(field(name).value).toBe(value);
    expect(host.textContent).toContain('Contact details saved on this device.');
    expect(focused()).toBe('outcome');
    expect(page.unsaved()).toBe(false);

    for (const name of Object.keys(typed)) type(name, '');
    await press('Save contact details');
    expect(v.save).toHaveBeenLastCalledWith({ requestId: ids[1], replaces: ids[0], details: details({ lines: ['', '', ''] }) });
    expect(page.unsaved()).toBe(false);
  });

  it('shows the saved details again and reads them again only when nothing is unsaved', async () => {
    const v = open(saved({ name: 'Rowan Vale', lines: ['example.invalid/rowan'] }));
    await flush();
    expect(field('name').value).toBe('Rowan Vale');
    expect(field('line1').value).toBe('example.invalid/rowan');
    type('place', 'Example Harbour');
    await leaveAndReturn();
    expect(field('place').value).toBe('Example Harbour');
    expect(v.read).toHaveBeenCalledTimes(1);
    type('place', '  ');
    await leaveAndReturn();
    expect(v.read).toHaveBeenCalledTimes(2);
  });

  it('names a refused field, keeps every word and focuses it', async () => {
    const v = open();
    await flush();
    type('name', 'é'.repeat(151));
    type('email', 'kept@example.invalid');
    await press('Save contact details');
    expect(v.save).not.toHaveBeenCalled();
    expect(focused()).toBe('name');
    expect(field('name').getAttribute('aria-invalid')).toBe('true');
    expect(host.textContent).toContain('Name can have 150 characters. Shorten it.');
    expect(field('name').value).toBe('é'.repeat(151));
    expect(field('email').value).toBe('kept@example.invalid');
    type('name', 'Row‮an');
    await press('Save contact details');
    expect(host.textContent).toContain('Name holds a line break, a tab or a hidden control character.');
    expect(v.save).not.toHaveBeenCalled();
  });

  it('counts characters and the shared contact total as the store does', () => {
    expect(refusedField(details({ name: '🙂'.repeat(150) }))).toBeNull();
    expect(refusedField(details({ phone: '1'.repeat(61) }))).toEqual({ field: 'phone', reason: 'long' });
    const full = details({ email: 'e'.repeat(200), phone: '1'.repeat(60), place: 'p'.repeat(137), lines: ['l'.repeat(200)] });
    expect(refusedField(full)).toBeNull();
    expect(refusedField({ ...full, place: 'p'.repeat(138) })).toEqual({ field: 'together', reason: 'long' });
    expect(refusedField(details({ name: ' می‌نا क्‍ष ' }))).toBeNull();
  });

  it('keeps the words after a save which was not written', async () => {
    const v = open();
    await flush();
    v.save.mockResolvedValueOnce({ outcome: 'refused', code: 'not_written' });
    type('name', 'Rowan');
    await press('Save contact details');
    expect(host.textContent).toContain('Kareero did not save your contact details. What you typed is still here. Try saving again.');
    expect(field('name').value).toBe('Rowan');
    expect(page.unsaved()).toBe(true);
    await press('Save contact details');
    expect(host.textContent).toContain('Contact details saved on this device.');
  });

  it('learns from the saved details that a save with a lost reply took effect', async () => {
    const v = open();
    await flush();
    v.save.mockResolvedValueOnce({ outcome: 'refused', code: 'outcome_unknown' });
    v.read.mockResolvedValueOnce(saved({ name: 'Rowan' }, ids[0]));
    type('name', 'Rowan');
    await press('Save contact details');
    expect(host.textContent).toContain('Contact details saved on this device.');
    expect(page.unsaved()).toBe(false);
  });

  it('says that its own unanswered save did arrive, not that the details were changed elsewhere', async () => {
    const own = 'Your earlier save did arrive. What you typed since differs from it and is not saved yet.';
    const v = open(saved({ name: 'Rowan' }));
    await flush();
    v.save.mockResolvedValueOnce({ outcome: 'refused', code: 'outcome_unknown' });
    v.read.mockResolvedValueOnce(saved({ name: 'Rowan' }));
    type('name', 'Rowan Vale');
    await press('Save contact details');
    // The first save lands, and the next one is told that the file has changed.
    v.save.mockResolvedValueOnce({ outcome: 'refused', code: 'changed' });
    v.read.mockResolvedValueOnce(saved({ name: 'Rowan Vale' }, ids[0]));
    type('place', 'Example Harbour');
    await press('Save contact details');
    expect(host.textContent).toContain(own);
    expect(host.textContent).not.toContain('changed elsewhere');
    expect(host.textContent).toContain('Saved now:');
    expect(field('place').value).toBe('Example Harbour');
    expect(button('Drop what I typed and show the saved details')).toBeDefined();
    await press('Save what I typed instead');
    expect(v.save).toHaveBeenLastCalledWith(expect.objectContaining({ replaces: ids[0] }));
    expect(host.textContent).toContain('Contact details saved on this device.');
  });

  it.each(['changed', 'outcome_unknown'] as const)(
    'asks nothing when its unanswered save holds what is typed: %s', async code => {
    const v = open();
    await flush();
    v.save.mockResolvedValueOnce({ outcome: 'refused', code: 'outcome_unknown' });
    type('name', 'Rowan');
    await press('Save contact details');
    v.save.mockResolvedValueOnce({ outcome: 'refused', code });
    v.read.mockResolvedValueOnce(saved({ name: 'Rowan' }, ids[0]));
    await press('Save contact details');
    expect(host.textContent).toContain('Contact details saved on this device.');
    expect(page.unsaved()).toBe(false);
  });

  it('still says that details saved by others were changed elsewhere after an unanswered save', async () => {
    const v = open();
    await flush();
    v.save.mockResolvedValueOnce({ outcome: 'refused', code: 'outcome_unknown' });
    type('name', 'Rowan');
    await press('Save contact details');
    v.save.mockResolvedValueOnce({ outcome: 'refused', code: 'changed' });
    v.read.mockResolvedValueOnce(saved({ name: 'Somebody Else' }));
    type('name', 'Rowan Vale');
    await press('Save contact details');
    expect(host.textContent).toContain('Your contact details were changed elsewhere since you opened them.');
    expect(host.textContent).not.toContain('did arrive');
  });

  it('does not call an unanswered save saved', async () => {
    vi.useFakeTimers();
    const v = open({ state: 'none' }, 50);
    await flush();
    v.save.mockReturnValueOnce(new Promise(() => {}));
    type('name', 'Rowan');
    button('Save contact details').focus();
    button('Save contact details').click();
    expect(button('Saving…').getAttribute('aria-disabled')).toBe('true');
    button('Saving…').click();
    await vi.advanceTimersByTimeAsync(60);
    expect(v.save).toHaveBeenCalledTimes(1);
    expect(host.textContent).toContain('Kareero could not confirm that your contact details were saved.');
    expect(field('name').value).toBe('Rowan');
    expect(page.unsaved()).toBe(true);
    expect(focused()).toBe('outcome');
  });

  it('keeps what is typed while a save is running, and the place of the cursor', async () => {
    const v = open();
    await flush();
    const reply = deferred<ContactDetailsResult>();
    v.save.mockReturnValueOnce(reply.promise);
    type('name', 'Rowan');
    button('Save contact details').click();
    field('place').focus();
    type('place', 'Harbour');
    field('place').setSelectionRange(2, 2);
    reply.resolve({ outcome: 'saved', revision: ids[0], details: details({ name: 'Rowan' }) });
    await flush();
    expect(field('place').value).toBe('Harbour');
    expect(focused()).toBe('place');
    expect(field('place').selectionStart).toBe(2);
    expect(host.textContent).toContain('What you changed since is not saved yet.');
    expect(page.unsaved()).toBe(true);
  });

  it.each([
    ['Save what I typed instead', 'My Name'],
    ['Drop what I typed and show the saved details', 'Their Name'],
  ])('asks when the details were changed elsewhere: %s', async (choice, shown) => {
    const v = open(saved({ name: 'Old Name' }));
    await flush();
    const theirs = saved({ name: 'Their Name' }, ids[2]);
    v.save.mockResolvedValueOnce({ outcome: 'refused', code: 'changed' });
    v.read.mockResolvedValue(theirs);
    type('name', 'My Name');
    await press('Save contact details');
    expect(host.textContent).toContain('Nothing was replaced and what you typed is still here.');
    expect(host.textContent).toContain('Their Name');
    expect(field('name').value).toBe('My Name');
    expect(focused()).toBe('outcome');
    expect(v.save).toHaveBeenCalledTimes(1);
    await press(choice);
    expect(field('name').value).toBe(shown);
    expect(page.unsaved()).toBe(false);
    if (shown === 'My Name') expect(v.save.mock.calls[1][0]).toMatchObject({ replaces: ids[2] });
    else expect(v.save).toHaveBeenCalledTimes(1);
  });

  it('says that the saved file is damaged and replaces it only on the press', async () => {
    const v = open({ state: 'unreadable', replaces: 'unreadable:abc' });
    await flush();
    expect(host.textContent).toContain('Kareero could not read your saved contact details.');
    expect(v.save).not.toHaveBeenCalled();
    type('name', 'Rowan');
    await press('Replace saved contact details');
    expect(v.save.mock.calls[0][0]).toMatchObject({ replaces: 'unreadable:abc' });
    expect(host.textContent).not.toContain('could not read');
    expect(button('Save contact details')).toBeTruthy();
  });

  it.each([null, { state: 'unreadable', replaces: null } as const])('offers only to try again when the details cannot be opened: %j', async first => {
    const v = open(first);
    await flush();
    expect(host.textContent).toContain('Kareero could not open your saved contact details. Nothing was changed.');
    expect(host.querySelector('input')).toBeNull();
    v.read.mockResolvedValue(saved({ name: 'Rowan' }));
    await press('Try again');
    expect(field('name').value).toBe('Rowan');
    expect(focused()).toBe('heading');
  });
});

describe('discarding, refusals and empty values', () => {
  it('drops what was typed only on Discard changes and shows the saved details again', async () => {
    const v = open(saved({ name: 'Rowan' }));
    await flush();
    type('name', 'Rowan Vale');
    type('place', 'Harbour');
    await press('Discard changes');
    expect(onDiscard).toHaveBeenLastCalledWith(true);
    expect(page.unsaved()).toBe(false);
    await leaveAndReturn();
    expect([field('name').value, field('place').value]).toEqual(['Rowan', '']);
    expect(v.save).not.toHaveBeenCalled();
    await press('Discard changes');
    expect(onDiscard).toHaveBeenLastCalledWith(false);
  });

  it('offers no discard while a save runs or while the page asks about details changed elsewhere', async () => {
    const v = open(saved({ name: 'Old Name' }));
    await flush();
    const reply = deferred<ContactDetailsResult>();
    v.save.mockReturnValueOnce(reply.promise);
    v.read.mockResolvedValue(saved({ name: 'Their Name' }, ids[2]));
    type('name', 'My Name');
    button('Save contact details').click();
    expect(button('Discard changes')).toBeUndefined();
    reply.resolve({ outcome: 'refused', code: 'changed' });
    await flush();
    expect(button('Discard changes')).toBeUndefined();
    expect(button('Drop what I typed and show the saved details')).toBeTruthy();
  });

  it.each([
    ['disk_full', 'because the disk is full', 'Free some space, then save again.'],
    ['no_permission', 'it is not allowed to write in its data folder', 'Give your account permission to write there, then save again.'],
    ['in_the_way', 'something else, such as a folder or a link, stands where', 'move away the folder or link named after your contact details, then save again.'],
  ] as const)('says why a save was not written and what to do: %s', async (cause, why, way) => {
    const v = open();
    await flush();
    v.save.mockResolvedValueOnce({ outcome: 'refused', code: 'not_written', cause });
    type('name', 'Rowan');
    await press('Save contact details');
    expect(host.textContent).toContain(why);
    expect(host.textContent).toContain(way);
    expect(field('name').value).toBe('Rowan');
    expect(focused()).toBe('outcome');
  });

  it.each([
    ['disk_full', 'Free some space, then try again.'],
    ['no_permission', 'Give your account permission to read the file in Kareero’s data folder, then try again.'],
    ['in_the_way', 'move away the folder or link named after your contact details, then try again.'],
  ] as const)('says why the saved details could not be opened: %s', async (cause, way) => {
    open({ state: 'unreadable', replaces: null, cause });
    await flush();
    expect(host.textContent).toContain('Nothing was changed.');
    expect(host.textContent).toContain(way);
  });

  it('counts a value without any visible character as not filled in', async () => {
    const v = open();
    await flush();
    for (const nothing of ['\u200d\u200f', ' \u2800 ', '\u3164\u00ad', '\ufeff']) {
      type('name', nothing);
      type('line2', nothing);
      expect(page.unsaved(), JSON.stringify(nothing)).toBe(false);
    }
    type('name', 'می\u200cنا');
    expect(page.unsaved()).toBe(true);
    expect(v.save).not.toHaveBeenCalled();
  });
});

describe('discarding after a save which was not confirmed', () => {
  const question = 'The last save may already have taken effect.';

  /** Career profile with these details, and a first save which answers only when the test says so. */
  async function lateSave() {
    vi.useFakeTimers();
    let stored: SavedContactDetails = saved({ name: 'Old Name' });
    const reply = deferred<ContactDetailsResult>();
    const save = vi.fn<ContactDetailsAdapter['save']>(async input => {
      const result = await reply.promise;
      stored = { state: 'saved', revision: input.requestId, details: input.details };
      return result;
    });
    const announce = vi.fn();
    let next = 0;
    const profile = createCareerProfile({
      adapter: { list: async () => ({ ok: true, value: [] }), get: vi.fn(), confirm: vi.fn(), check: vi.fn() },
      contactDetails: { read: async () => stored, save }, applicantEnrollment: null, applicantReturn: null,
      makeId: () => ids[next++], deadlineMs: 50, onBack: vi.fn(), announce,
    });
    profile.mount(host);
    await flush();
    await press('Name and contact details');
    type('name', 'New Name');
    button('Save contact details').click();
    await vi.advanceTimersByTimeAsync(60);
    expect(host.textContent).toContain('Kareero could not confirm that your contact details were saved.');
    const finish = async () => { reply.resolve({ outcome: 'refused', code: 'outcome_unknown' }); await flush(); };
    return { profile, finish, announce, save };
  }

  it('asks first, and keeps every word when the person says so', async () => {
    const v = await lateSave();
    await press('Discard changes');
    expect(host.textContent).toContain(question);
    expect(focused()).toBe('keep');
    await press('Keep what I typed');
    expect(host.textContent).not.toContain(question);
    expect(field('name').value).toBe('New Name');
    expect(focused()).toBe('discard');
    v.profile.dispose();
  });

  it('claims nothing about what is saved, and says nothing about it at the next visit', async () => {
    const v = await lateSave();
    await press('Discard changes');
    await press('Discard what I typed');
    expect(host.textContent).toContain('The last save may still have taken effect.');
    expect(host.textContent).not.toContain('unsaved changes to the contact details were discarded');
    expect((document.activeElement as HTMLElement).textContent).toBe('Name and contact details');
    await v.finish();
    await press('Name and contact details');
    expect(field('name').value).toBe('New Name');
    await press('Back to Career profile');
    expect(host.textContent).not.toContain('discarded');
    v.profile.dispose();
  });

  const stillStands = 'The last save may still have taken effect.';

  it('no longer asks after a later save is confirmed', async () => {
    const v = await lateSave();
    await v.finish();
    v.save.mockImplementationOnce(async input => ({ outcome: 'saved', revision: input.requestId, details: input.details }));
    await press('Save contact details');
    expect(host.textContent).toContain('Contact details saved on this device.');
    type('name', 'Third Name');
    await press('Discard changes');
    expect(host.textContent).not.toContain(question);
    expect(host.textContent).not.toContain(stillStands);
    expect(host.textContent).toContain('Your unsaved changes to the contact details were discarded.');
    v.profile.dispose();
  });

  it('no longer asks once the saved details are read again', async () => {
    const v = await lateSave();
    await press('Discard changes');
    await press('Discard what I typed');
    await v.finish();
    await press('Name and contact details');
    type('name', 'Third Name');
    await press('Discard changes');
    expect(host.textContent).not.toContain(question);
    expect(host.textContent).not.toContain(stillStands);
    v.profile.dispose();
  });

  it('says on Career profile that the save could not be confirmed, not that it was not made', async () => {
    const v = await lateSave();
    await v.finish();
    await press('Back to Career profile');
    expect(host.textContent).toContain('Kareero could not confirm that your contact details were saved.');
    expect(host.textContent).not.toContain('changes which are not saved yet');
    v.profile.dispose();
  });

  it.each([false, true])('says and announces that the last save may stand when the old words are typed back (asked first: %s)', async asked => {
    const v = await lateSave();
    await v.finish();
    if (asked) await press('Discard changes');
    type('name', 'Old Name');
    v.announce.mockClear();
    await press(asked ? 'Discard what I typed' : 'Discard changes');
    expect(host.textContent).toContain(stillStands);
    expect(host.textContent).not.toContain('What you typed was discarded.');
    expect(v.announce).toHaveBeenCalledWith(expect.stringContaining(stillStands));
    v.profile.dispose();
  });

  it('drops the sentence about discarded changes once the details are opened again', async () => {
    const profile = createCareerProfile({
      adapter: { list: async () => ({ ok: true, value: [] }), get: vi.fn(), confirm: vi.fn(), check: vi.fn() },
      contactDetails: { read: async () => ({ state: 'none' }), save: vi.fn() }, applicantEnrollment: null, applicantReturn: null,
      onBack: vi.fn(),
    });
    profile.mount(host);
    await flush();
    await press('Name and contact details');
    type('name', 'Rowan');
    await press('Discard changes');
    expect(host.textContent).toContain('Your unsaved changes to the contact details were discarded.');
    await press('Name and contact details');
    await press('Back to Career profile');
    expect(host.textContent).not.toContain('discarded');
    profile.dispose();
  });
});

describe('contact details adapter', () => {
  it('keeps the named reason of a refusal and of a file which cannot be opened, and no other', async () => {
    const call = vi.fn().mockResolvedValueOnce({ state: 'unreadable', replaces: null, cause: 'no_permission' })
      .mockResolvedValueOnce({ state: 'unreadable', replaces: null, cause: 'elsewise' })
      .mockRejectedValueOnce({ code: 'not_written', cause: 'disk_full' })
      .mockRejectedValueOnce({ code: 'not_written', cause: 'elsewise' });
    const adapter = createContactDetailsAdapter(call);
    expect(await adapter.read()).toEqual({ state: 'unreadable', replaces: null, cause: 'no_permission' });
    expect(await adapter.read()).toBeNull();
    const input = { requestId: ids[0], replaces: null, details: details() };
    expect(await adapter.save(input)).toEqual({ outcome: 'refused', code: 'not_written', cause: 'disk_full' });
    expect(await adapter.save(input)).toEqual({ outcome: 'refused', code: 'not_written' });
  });

  const input = { requestId: ids[0], replaces: null, details: details({ name: 'Rowan' }) };
  const record = { state: 'saved', version: '1', revision: ids[0], savedAt: '2026-01-01T00:00:00.000Z', details: { name: 'Rowan', lines: [] } };

  it('reads the three states and fills an absent value with an empty one', async () => {
    const call = vi.fn().mockResolvedValueOnce({ state: 'none' }).mockResolvedValueOnce(record).mockResolvedValueOnce({ state: 'unreadable', replaces: null });
    const adapter = createContactDetailsAdapter(call);
    expect(await adapter.read()).toEqual({ state: 'none' });
    expect(await adapter.read()).toEqual({ state: 'saved', revision: ids[0], details: details({ name: 'Rowan' }) });
    expect(await adapter.read()).toEqual({ state: 'unreadable', replaces: null });
    expect(call).toHaveBeenCalledWith('read_contact_details');
  });

  it.each([{ ...record, extra: 1 }, { ...record, version: '2' }, { ...record, details: { lines: [1] } }, {}, null])('relies on no other reply: %j', async reply => {
    expect(await createContactDetailsAdapter(vi.fn().mockResolvedValue(reply)).read()).toBeNull();
  });

  it('sends the save as typed and keeps each refusal apart', async () => {
    const call = vi.fn().mockResolvedValueOnce(record)
      .mockRejectedValueOnce({ code: 'changed' }).mockRejectedValueOnce({ code: 'not_written' })
      .mockRejectedValueOnce({ code: 'validation', field: 'line2' })
      .mockRejectedValueOnce('lost').mockResolvedValueOnce({ ...record, revision: ids[1] });
    const adapter = createContactDetailsAdapter(call);
    expect(await adapter.save(input)).toMatchObject({ outcome: 'saved', revision: ids[0] });
    expect(call).toHaveBeenLastCalledWith('save_contact_details', { input });
    expect(await adapter.save(input)).toEqual({ outcome: 'refused', code: 'changed' });
    expect(await adapter.save(input)).toEqual({ outcome: 'refused', code: 'not_written' });
    expect(await adapter.save(input)).toEqual({ outcome: 'refused', code: 'validation', field: 'line2' });
    expect(await adapter.save(input)).toEqual({ outcome: 'refused', code: 'outcome_unknown' });
    expect(await adapter.save(input)).toEqual({ outcome: 'refused', code: 'outcome_unknown' });
  });
});
