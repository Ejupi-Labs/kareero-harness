// @vitest-environment jsdom
// What the pages say about the person's contact details beside a document, the
// way to add them and back, and a refused preparation. Invented people and work.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createCareerProfile } from './career-profile';
import type { ContactDetails, ContactDetailsAdapter, SavedContactDetails } from './contact-details';
import { draftContext, draftFixture, fixtureId as id } from './campaign-cv-draft.test-fixture';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { mountCampaignLetterEditor } from './campaign-letter-editor';
import { emptyLetterWording } from './campaign-letter-draft';
import type { CvDraftService, OrderRequest, OrderSave } from './campaign-cv-draft';
import { cvControl, flushRestore as flush, openSectionRestoreRoute, sectionRestoreFixture } from './campaign-cv-restore.test-fixture';
import { createCampaignReviewedMaterial, validHistoricalMaterial, type MaterialRequest,
  type MaterialService } from './campaign-reviewed-material';
import { blockOf, createContactNotices, type ContactAccess, type NoticeDocument } from './document-contact-notices';
import type { DocumentContactDetails } from './document-lines';
import type { Fact } from './local-profile-facts';
import { SavedCvReceipts } from './saved-cv-receipt';

const missingAll = 'Kareero did not add your name or contact details to this document.';
const missingName = 'Kareero did not add your name to this document.';
const missingReach = 'Kareero did not add an email or phone to this document.';
const changed = 'Your contact details changed after this document was prepared.';
const twice = 'Your name is also in the text, so it appears twice.';
const unreadable = 'Kareero could not read your contact details.';

const typed: ContactDetails = { name: 'Noa Example', email: 'noa@example.invalid', phone: '', place: '', lines: [] };
const saved = (details: Partial<ContactDetails> = {}): SavedContactDetails =>
  ({ state: 'saved', revision: id(700), details: { ...typed, ...details } });
const block: DocumentContactDetails = { version: '1', name: 'Noa Example', email: 'noa@example.invalid', lines: [] };

const cleanup: (() => void)[] = [];
afterEach(() => {
  for (const close of cleanup.splice(0)) close();
  document.body.replaceChildren();
});

const buttons = (area: Element) => [...area.querySelectorAll('button')].map(node => node.textContent);
const button = (area: Element, label: string) =>
  [...area.querySelectorAll('button')].find(node => node.textContent === label)!;
const words = (area: Element) => [...area.querySelectorAll('p')].map(node => node.textContent);

async function shown(draft: NoticeDocument['draft'], reply: SavedContactDetails | null, extra: Partial<NoticeDocument> = {}) {
  const returned: ((said?: string) => void)[] = [];
  let answer = reply;
  const access: ContactAccess = { read: async () => answer, open: back => { returned.push(back); } };
  const controller = createContactNotices({ access, mark: () => {}, active: () => true });
  const node = controller.node(document, { key: 'one', draft, remedy: 'Prepare it again.', ...extra });
  document.body.append(node);
  await flush();
  return { node, returned, save(next: SavedContactDetails) { answer = next; } };
}

describe('what a document says about the contact details', () => {
  const draft = (contactDetails?: DocumentContactDetails, text = 'Warehouse role') =>
    ({ ...contactDetails ? { contactDetails } : {}, paragraphs: [{ text }] });

  it('says that none were added, and offers to add them', async () => {
    const { node } = await shown(draft(), { state: 'none' });
    expect(words(node)).toEqual([missingAll]);
    expect(buttons(node)).toEqual(['Add contact details']);
  });

  it.each([
    [{ version: '1', email: 'noa@example.invalid', lines: [] }, { name: '' }, [missingName]],
    [{ version: '1', name: 'Noa Example', place: 'Example town', lines: [] }, { email: '', place: 'Example town' }, [missingReach]],
    [{ version: '1', lines: ['example.invalid/noa'] }, { name: '', email: '', lines: ['example.invalid/noa'] }, [missingName, missingReach]],
  ] as const)('names what is missing: %#', async (held, details, said) => {
    const { node } = await shown(draft(held as unknown as DocumentContactDetails), saved(details as Partial<ContactDetails>));
    expect(words(node)).toEqual(said);
  });

  it('says nothing of a document which holds the saved name and a way to reach the person', async () => {
    const { node } = await shown(draft(block), saved());
    expect(node.hidden).toBe(true);
  });

  it.each([[saved({ name: 'Other Example' })], [{ state: 'none' } as SavedContactDetails]])(
    'says that the saved details changed and what to do: %#', async reply => {
      const { node } = await shown(draft(block), reply);
      expect(words(node)).toEqual([changed, 'Prepare it again.']);
    });

  it('leaves out the offer to add what is saved already', async () => {
    const { node } = await shown(draft(), saved());
    expect(words(node)).toEqual([missingAll, changed, 'Prepare it again.']);
    expect(buttons(node)).toEqual([]);
  });

  it('says that the name appears twice when a line of the text is exactly the name', async () => {
    const own = await shown(draft(block, 'With regards\nNoa Example '), saved());
    expect(words(own.node)).toEqual([twice, 'Change the text if you want your name once.']);
    const other = await shown(draft(block, 'Noa Example kept the stock records.'), saved());
    expect(other.node.hidden).toBe(true);
    const outside = await shown(draft(block), saved(), { text: ['Noa Example'] });
    expect(words(outside.node)[0]).toBe(twice);
  });

  it('says nothing about the saved details when the desktop gives no answer', async () => {
    const { node } = await shown(draft(block), null);
    expect(node.hidden).toBe(true);
  });

  it('says that the details cannot be read and opens Career profile', async () => {
    const { node, returned, save } = await shown(draft(block), { state: 'unreadable', replaces: 'a'.repeat(64) });
    expect(words(node)).toEqual([unreadable]);
    button(node, 'Open Career profile').click();
    save(saved());
    returned[0]();
    await flush();
    // The focus stays on words which say something.
    expect(document.activeElement).toBe(node);
    expect(words(node)).toEqual(['This document holds your saved contact details.']);
  });

  it('returns to the same words, reads again and keeps the focus on them', async () => {
    const { node, returned, save } = await shown(draft(), { state: 'none' });
    button(node, 'Add contact details').click();
    save(saved());
    returned[0]();
    expect(document.activeElement).toBe(button(node, 'Add contact details'));
    await flush();
    expect(words(node)).toEqual([missingAll, changed, 'Prepare it again.']);
    expect(document.activeElement).toBe(node);
  });

  it('builds the block which a preparation would write', () => {
    expect(blockOf({ name: '', email: '', phone: '', place: '', lines: [] })).toBeNull();
    expect(blockOf(typed)).toEqual(block);
  });
});

describe('the page of contact details opened over a document', () => {
  it('keeps what was typed and leads back to the document', async () => {
    const adapter: ContactDetailsAdapter = { read: async () => ({ state: 'none' }),
      save: async () => ({ outcome: 'refused', code: 'not_written' }) };
    const profile = createCareerProfile({ makeId: () => id(701), onBack: vi.fn(), contactDetails: adapter });
    const back = vi.fn();
    const open = () => {
      const panel = document.body.appendChild(document.createElement('main'));
      const leave = profile.mountContactDetails(panel, back);
      return { panel, leave: () => { leave(); panel.remove(); } };
    };
    const first = open();
    await flush();
    const name = () => document.querySelector<HTMLInputElement>('[data-contact-field="name"]')!;
    name().value = 'Noa Example';
    name().dispatchEvent(new Event('input', { bubbles: true }));
    expect(button(first.panel, 'Back to Career profile')).toBeUndefined();
    button(first.panel, 'Back to the document').click();
    expect(back).toHaveBeenCalledTimes(1);
    first.leave();
    const second = open();
    expect(name().value).toBe('Noa Example');
    button(second.panel, 'Discard changes').click();
    expect(back).toHaveBeenCalledTimes(2);
    // The page of the document says what was dropped, not Career profile later.
    expect(back).toHaveBeenLastCalledWith('Your unsaved changes to the contact details were discarded.');
    second.leave();
    profile.dispose();
  });
});

it('reads the saved details again on every drawing and after every save', async () => {
  let answer: SavedContactDetails = { state: 'unreadable', replaces: 'a'.repeat(64) };
  const saves = new Set<() => void>();
  const access: ContactAccess = { read: vi.fn(async () => answer),
    watch: listener => { saves.add(listener); return () => { saves.delete(listener); }; } };
  const controller = createContactNotices({ access, mark: () => {}, active: () => true });
  const document_ = { key: 'one', draft: { contactDetails: block, paragraphs: [] }, remedy: 'Prepare it again.' };
  const first = document.body.appendChild(controller.node(document, document_));
  await flush();
  expect(words(first)).toEqual([unreadable, 'Open Career profile, then Name and contact details.']);
  answer = saved();
  const again = document.body.appendChild(controller.node(document, document_));
  await flush();
  expect(again.hidden).toBe(true);
  answer = saved({ name: 'Other Example' });
  saves.forEach(listener => listener());
  await flush();
  expect(words(again)).toEqual([changed, 'Prepare it again.']);
  controller.dispose();
  expect(saves.size).toBe(0);
});

it('says after the return which typed words were discarded over the document', async () => {
  const { node, returned } = await shown({ paragraphs: [] }, { state: 'none' });
  button(node, 'Add contact details').click();
  returned[0]('Your unsaved changes to the contact details were discarded.');
  await flush();
  expect(words(node)).toEqual(['Your unsaved changes to the contact details were discarded.', missingAll]);
  expect(node.contains(document.activeElement)).toBe(true);
});

it('keeps no words about dropped typing past a later return or a later save', async () => {
  const saves = new Set<() => void>(), returned: ((said?: string) => void)[] = [];
  const access: ContactAccess = { read: async () => ({ state: 'none' }), open: back => { returned.push(back); },
    watch: listener => { saves.add(listener); return () => { saves.delete(listener); }; } };
  const controller = createContactNotices({ access, mark: () => {}, active: () => true });
  const node = document.body.appendChild(controller.node(document, { key: 'one', draft: { paragraphs: [] }, remedy: 'Prepare it again.' }));
  await flush();
  const dropped = 'Your unsaved changes to the contact details were discarded.';
  const visit = async (said?: string) => {
    button(node, 'Add contact details').click();
    returned.at(-1)!(said);
    await flush();
  };
  await visit(dropped);
  expect(words(node)).toEqual([dropped, missingAll]);
  await visit();
  expect(words(node)).toEqual([missingAll]);
  await visit(dropped);
  saves.forEach(listener => listener());
  await flush();
  expect(words(node)).toEqual([missingAll]);
  controller.dispose();
});

it('says what was dropped and what a later save changed, over a saved CV draft of the application', async () => {
  let answer: SavedContactDetails = { state: 'none' };
  const adapter: ContactDetailsAdapter = { read: async () => answer, save: async ({ requestId, details }) => {
    answer = { state: 'saved', revision: requestId, details };
    return { outcome: 'saved', revision: requestId, details };
  } };
  const f = sectionRestoreFixture();
  const route = await openSectionRestoreRoute('Direct', f.root, () => f.before, async () => null, undefined, adapter);
  cleanup.push(route.dispose);
  await flush();
  const page = route.host.querySelector<HTMLElement>('#main-content')!;
  const open = async () => {
    button(page, 'Add contact details').click();
    await flush();
    const panel = route.host.querySelector<HTMLElement>('#main-content')!;
    const name = panel.querySelector<HTMLInputElement>('[data-contact-field="name"]')!;
    name.value = 'Noa Example';
    name.dispatchEvent(new Event('input', { bubbles: true }));
    return panel;
  };
  const dropped = 'Your unsaved changes to the contact details were discarded.';
  button(await open(), 'Discard changes').click();
  await flush();
  expect(words(page)).toContain(dropped);
  expect(route.host.querySelector('[role="status"][aria-live="polite"]')!.textContent).toBe(dropped);

  const panel = await open();
  button(panel, 'Save contact details').click();
  await flush();
  // The page below already follows the save, before the person returns to it.
  expect(words(page)).toContain(changed);
  expect(words(page)).not.toContain(dropped);
  button(panel, 'Back to the document').click();
  await flush();
  expect(words(page)).toContain(changed);
  expect(words(page)).not.toContain(dropped);
});

it('follows the fields of the letter editor with the sentence about the name, and every save', async () => {
  const review = structuredClone(draftFixture().review);
  review.draft.request.kind = 'letter';
  review.draft.contactDetails = block;
  const root = document.body.appendChild(document.createElement('main'));
  let ordinal = 0;
  const page = mountCampaignLetterEditor(root, { original: review, editable: true, onBack: vi.fn(),
    makeRequestId: () => id(760 + ordinal), contactDetails: { read: async () => saved() },
    save: async input => ({ status: 'saved', revision: { id: id(770 + ordinal), original: review.operation, parent: null,
      ordinal: ++ordinal, author: 'local_person', savedAt: '2026-12-10T12:30:45Z', before: emptyLetterWording(),
      wording: input.wording, changedSlots: ['closing'] } }) });
  cleanup.push(page.dispose);
  await flush();
  const closing = [...root.querySelectorAll('textarea')].at(-1)!;
  const type = (value: string) => {
    closing.value = value;
    closing.dispatchEvent(new Event('input', { bubbles: true }));
  };
  const said = () => [...root.querySelectorAll('p')].filter(node => node.textContent === twice && !node.closest('[hidden]')).length;
  expect(said()).toBe(0);
  type('Kind regards,\nNoa Example');
  expect(said()).toBe(1);
  button(root, 'Save letter draft').click();
  await flush();
  expect(root.textContent).toContain('Draft saved.');
  expect(said()).toBe(1);
  // It stands by the save button, below the fields, so no field moves under it.
  const sentence = [...root.querySelectorAll('p')].find(node => node.textContent === twice)!;
  expect(closing.compareDocumentPosition(sentence) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  type('Kind regards,');
  expect(said()).toBe(0);
});

it('names no button for a saved CV draft which already holds the saved details', async () => {
  const before = structuredClone(draftFixture());
  const request: OrderRequest = { binding: before.binding, requestId: id(730), parent: before.head.operation,
    order: before.head.order, intent: { kind: 'use_details', contactDetails: block } };
  const operation = { operationId: id(730), reviewDigest: 'e'.repeat(64) };
  const revision = { ...before.head, ordinal: 2, parent: before.head.operation, operation, contactDetailsFrom: id(730) };
  const held = structuredClone(before);
  held.previous = before.head;
  held.head = revision;
  held.review.operation = operation;
  held.review.draft.request.operationId = operation.operationId;
  held.review.draft.contactDetails = block;
  held.requests = { saves: [{ request, payloadDigest: 'd'.repeat(64), outcome: { state: 'committed', revision } }], nextBefore: null };
  const original = structuredClone(before.review);
  const unused = async () => ({ ok: false as const, reason: 'unused' });
  const nothing = async () => ({ outcome: 'unavailable' as const });
  const service: MaterialService = { facts: async () => ({ outcome: 'available', value: original.draft.facts }),
    documents: async () => ({ outcome: 'available', value: { documents: [], nextBefore: null } }),
    narrative: nothing, list: async () => ({ outcome: 'available', value: { reviews: [original], nextBefore: null } }),
    review: nothing, present: async () => ({ outcome: 'available', value: original }), save: nothing, check: nothing };
  const root = document.body.appendChild(document.createElement('main'));
  const page = createCampaignReviewedMaterial({ context: draftContext, service, onBack: vi.fn(), makeId: () => id(720),
    contactDetails: { read: async () => saved() },
    cvDrafts: { read: async () => ({ ok: true, value: structuredClone(held) }), takeover: unused, stage: unused, save: unused,
      check: unused, history: unused, presentFile: unused, saveFile: unused, checkFile: unused } });
  page.mount(root);
  cleanup.push(() => page.dispose());
  await flush();
  root.querySelector<HTMLButtonElement>(`[data-material-focus="open-${original.operation.operationId}"]`)!.click();
  await flush();
  expect(root.textContent).toContain('The saved CV draft already holds them.');
  expect(root.textContent).not.toContain('Use my new contact details');
});

it('says that the draft holds the new details also on the return from saving its file', async () => {
  const before = structuredClone(draftFixture());
  // A receipt for a saved file is accepted only for a complete publication.
  Object.assign(before.binding.scope.publication, { sourceUrl: 'https://example.invalid/42',
    apiUrl: 'https://example.invalid/api/42', observedAt: 1_765_000_000, title: 'Warehouse role',
    organization: null, location: null });
  let head = before;
  let request: OrderRequest | undefined;
  const document_ = { fileVersionId: id(740), filename: 'CV variant.docx', format: 'docx' as const,
    interpretation: 'document' as const, contentDigest: before.review.contentDigest, byteLength: 15,
    parentVersionId: null, duplicateOf: null };
  const original = structuredClone(before.review);
  const unused = async () => ({ ok: false as const, reason: 'unused' });
  const nothing = async () => ({ outcome: 'unavailable' as const });
  const service: MaterialService = { facts: async () => ({ outcome: 'available', value: original.draft.facts }),
    documents: async () => ({ outcome: 'available', value: { documents: [], nextBefore: null } }),
    narrative: nothing, list: async () => ({ outcome: 'available', value: { reviews: [original], nextBefore: null } }),
    review: nothing, present: async () => ({ outcome: 'available', value: original }), save: nothing, check: nothing };
  const saveFile = vi.fn(async () => ({ ok: true as const, value: { binding: head.binding, revision: head.head.operation,
    document: document_, origin: { kind: 'generated' as const, review: head.head.operation } } }));
  const root = document.body.appendChild(document.createElement('main'));
  const page = createCampaignReviewedMaterial({ context: draftContext, service, onBack: vi.fn(), makeId: () => id(720),
    contactDetails: { read: async () => saved() }, cvReceipts: new SavedCvReceipts(draftContext.selection.goalId, vi.fn()),
    cvDrafts: { read: async () => ({ ok: true, value: structuredClone(head) }), takeover: unused, check: unused,
      history: unused, checkFile: unused, saveFile,
      stage: async input => {
        request = input;
        return { ok: true, value: { request: input, payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' } } };
      },
      save: async ({ requestId }) => {
        const operation = { operationId: requestId, reviewDigest: 'e'.repeat(64) };
        const revision = { ...before.head, ordinal: 2, parent: before.head.operation, operation,
          contactDetailsFrom: requestId };
        const committed: OrderSave = { request: request!, payloadDigest: 'd'.repeat(64),
          outcome: { state: 'committed', revision } };
        head = structuredClone(before);
        head.previous = before.head;
        head.head = revision;
        head.review.operation = operation;
        head.review.draft.request.operationId = requestId;
        head.review.draft.contactDetails = block;
        head.requests = { saves: [committed], nextBefore: null };
        return { ok: true, value: committed };
      },
      presentFile: async () => ({ ok: true, value: { binding: head.binding, revision: head.head.operation,
        review: structuredClone(head.review) } }) } });
  page.mount(root);
  cleanup.push(() => page.dispose());
  await flush();
  root.querySelector<HTMLButtonElement>(`[data-material-focus="open-${original.operation.operationId}"]`)!.click();
  await flush();
  button(root, 'Open saved CV draft').focus();
  button(root, 'Open saved CV draft').click();
  await flush();
  button(root, 'Use my new contact details').click();
  await flush();
  cvControl(root, 'present-file').click();
  await flush();
  cvControl(root, 'save-file').click();
  await flush();
  expect(saveFile).toHaveBeenCalledTimes(1);
  button(root, 'Back to document preparation').click();
  await flush();
  // The page kept after a file save, and not a new drawing of it.
  expect(root.textContent).toContain(document_.filename);
  expect(root.textContent).toContain('The saved CV draft already holds them.');
  expect(root.textContent).not.toContain('Use my new contact details');
});

const fact: Fact = { id: id(705), revision: id(706), kind: 'employment', contribution: 'Counted test cartons.',
  source: 'Synthetic notes', confirmedAt: '2026-12-01T09:00:00.000Z' };
const context = { campaignId: id(1), assessmentId: id(2),
  selection: { goalId: id(3), vacancyId: id(4), postingIndex: null, revision: 'a'.repeat(64) } };

function preparation(outcome: 'contact_unreadable' | 'too_long', open?: ContactAccess['open']) {
  const service: MaterialService = {
    facts: async () => ({ outcome: 'available', value: [fact] }),
    documents: async () => ({ outcome: 'available', value: { documents: [], nextBefore: null } }),
    narrative: async () => ({ outcome: 'unavailable' }),
    list: async () => ({ outcome: 'available', value: { reviews: [], nextBefore: null } }),
    review: vi.fn(async (_: MaterialRequest) => ({ outcome })),
    present: async () => ({ outcome: 'unavailable' }),
    save: async () => ({ outcome: 'unavailable' }),
    check: async () => ({ outcome: 'unavailable' }),
  };
  const root = document.body.appendChild(document.createElement('main'));
  const page = createCampaignReviewedMaterial({ context, service, onBack: vi.fn(), makeId: () => id(708),
    contactDetails: { read: async () => null, open } });
  page.mount(root);
  cleanup.push(() => page.dispose());
  const control = <T extends HTMLElement>(name: string) => root.querySelector<T>(`[data-material-focus="${name}"]`)!;
  const prepare = async () => {
    await flush();
    const language = control<HTMLInputElement>('language');
    language.value = 'en';
    language.dispatchEvent(new Event('input'));
    control<HTMLInputElement>(`fact-${fact.id}`).click();
    control('review').focus();
    control('review').click();
    await flush();
  };
  return { root, service, control, prepare };
}

describe('a preparation which the contact details stop', () => {
  it('says that nothing was prepared and opens Career profile, without a review to check', async () => {
    const open = vi.fn();
    const page = preparation('contact_unreadable', open);
    await page.prepare();
    expect(page.root.textContent).toContain('Kareero could not read your contact details, so nothing was prepared.');
    expect(page.control('check-review')).toBeNull();
    expect(document.activeElement).toBe(page.control('review'));
    expect(page.control('review').getAttribute('aria-disabled')).toBeNull();
    page.control('contact-profile').click();
    expect(open).toHaveBeenCalledTimes(1);
    // What the page of details dropped is said beside its button, until the next return.
    const back = open.mock.calls[0][0] as (said?: string) => void;
    const dropped = 'Your unsaved changes to the contact details were discarded.';
    back(dropped);
    expect(page.control('contact-profile').previousElementSibling!.textContent).toBe(dropped);
    expect(document.activeElement).toBe(page.control('contact-profile'));
    back();
    expect(page.root.textContent).not.toContain(dropped);
  });

  it('says how to make a document fit', async () => {
    const page = preparation('too_long');
    await page.prepare();
    expect(page.root.textContent).toContain('This document is too long with your contact details, so nothing was prepared.');
    expect(page.control('check-review')).toBeNull();
    expect(page.control('contact-profile')).toBeNull();
  });
});

function editor(access: ContactAccess, stage: CvDraftService['stage']) {
  const view = structuredClone(draftFixture());
  const host = document.body.appendChild(document.createElement('main'));
  const unused = async () => ({ ok: false as const, reason: 'unused' });
  const mounted = mountCampaignCvDraft(host, { initial: view, makeId: () => id(710), onBack: vi.fn(),
    contactDetails: access, documentIsValid: () => false,
    reviewIsValid: review => validHistoricalMaterial(review, draftContext.selection.goalId),
    service: { read: unused, takeover: unused, stage, save: unused, check: unused, history: unused,
      presentFile: unused, saveFile: unused, checkFile: unused } });
  cleanup.push(mounted.dispose);
  return { host, view };
}

describe('a saved CV draft and new contact details', () => {
  it('stages them with the order of the saved revision', async () => {
    const stage = vi.fn(async (_: OrderRequest) => ({ ok: false as const, reason: 'unavailable' }));
    const { host, view } = editor({ read: async () => saved() }, stage);
    await flush();
    expect(host.textContent).toContain(missingAll);
    button(host, 'Use my new contact details').click();
    await flush();
    expect(stage).toHaveBeenCalledTimes(1);
    expect(stage.mock.calls[0][0].order).toEqual(view.head.order);
    expect(stage.mock.calls[0][0].intent).toEqual({ kind: 'use_details', contactDetails: block });
  });

  it.each([
    ['contact_details_changed', 'Your saved contact details changed again, so the CV was not changed.'],
    ['contact_details_unreadable', 'Kareero could not read your contact details, so the CV was not changed.'],
    ['too_long_with_contact_details', 'This CV is too long with your new contact details, so it was not changed.'],
  ])('says that the CV was not changed after %s and holds nothing back', async (reason, said) => {
    const stage = vi.fn(async (_: OrderRequest) => ({ ok: false as const, reason }));
    const { host } = editor({ read: async () => saved() }, stage);
    await flush();
    button(host, 'Use my new contact details').focus();
    button(host, 'Use my new contact details').click();
    await flush();
    expect(host.textContent).toContain(said);
    expect(host.textContent).not.toContain('Check this save');
    expect(button(host, 'Use my new contact details').getAttribute('aria-disabled')).toBeNull();
    expect(document.activeElement).not.toBe(document.body);
  });
});

it('opens the page of details over a saved CV draft and returns to it', async () => {
  const f = sectionRestoreFixture();
  const route = await openSectionRestoreRoute('Direct', f.root, () => f.before, async () => null);
  cleanup.push(route.dispose);
  await flush();
  const draftPage = route.host.querySelector<HTMLElement>('#main-content')!;
  button(draftPage, 'Add contact details').click();
  await flush();
  const panel = route.host.querySelector<HTMLElement>('#main-content')!;
  expect(panel).not.toBe(draftPage);
  expect(draftPage.hidden).toBe(true);
  expect(draftPage.hasAttribute('inert')).toBe(true);
  expect(panel.querySelector('h1')!.textContent).toBe('Name and contact details');
  button(panel, 'Back to the document').click();
  await flush();
  expect(route.host.querySelector('#main-content')).toBe(draftPage);
  expect(draftPage.hidden).toBe(false);
  expect(panel.isConnected).toBe(false);
  expect(document.activeElement).toBe(button(draftPage, 'Add contact details'));
});


it('waits while a moved section is not saved yet', async () => {
  const stage = vi.fn(async (_: OrderRequest) => ({ ok: false as const, reason: 'unused' }));
  const { host } = editor({ read: async () => saved() }, stage);
  await flush();
  cvControl(host, 'down-' + draftFixture().head.order[0].id).click();
  await flush();
  expect(button(host, 'Use my new contact details').getAttribute('aria-disabled')).toBe('true');
  expect(host.textContent).toContain('Save or undo your unfinished change to use them.');
  button(host, 'Use my new contact details').click();
  expect(stage).not.toHaveBeenCalled();
});

it('saves new contact details as their own revision and shows them with the CV', async () => {
  const before = structuredClone(draftFixture());
  let head = before;
  let committed: OrderSave | undefined;
  const staged = vi.fn(async (request: OrderRequest) => ({ ok: true as const,
    value: { request, payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' as const } } }));
  const save = vi.fn(async (input: { requestId: string }) => {
    const request = staged.mock.calls[0][0];
    const operation = { operationId: input.requestId, reviewDigest: 'e'.repeat(64) };
    const revision = { ...before.head, ordinal: 2, parent: before.head.operation, operation,
      contactDetailsFrom: input.requestId };
    committed = { request, payloadDigest: 'd'.repeat(64), outcome: { state: 'committed', revision } };
    head = structuredClone(before);
    head.previous = before.head;
    head.head = revision;
    head.review.operation = operation;
    head.review.draft.request.operationId = operation.operationId;
    head.review.draft.contactDetails = block;
    head.requests = { saves: [committed], nextBefore: null };
    return { ok: true as const, value: committed };
  });
  const host = document.body.appendChild(document.createElement('main'));
  const unused = async () => ({ ok: false as const, reason: 'unused' });
  const mounted = mountCampaignCvDraft(host, { initial: before, makeId: () => id(711), onBack: vi.fn(),
    contactDetails: { read: async () => saved() }, documentIsValid: () => false,
    reviewIsValid: review => validHistoricalMaterial(review, draftContext.selection.goalId),
    service: { read: async () => ({ ok: true, value: structuredClone(head) }), takeover: unused, stage: staged, save,
      check: unused, history: unused, presentFile: unused, saveFile: unused, checkFile: unused } });
  cleanup.push(mounted.dispose);
  await flush();
  button(host, 'Use my new contact details').focus();
  button(host, 'Use my new contact details').click();
  await flush();
  expect(save).toHaveBeenCalledTimes(1);
  expect(host.textContent).toContain('Saved revision 2 with changed contact details.');
  expect([...host.querySelectorAll('[data-cv-paragraph^="contact-"]')].map(node => node.textContent))
    .toEqual(['Noa Example', 'noa@example.invalid']);
  expect(button(host, 'Use my new contact details')).toBeUndefined();
  expect(document.activeElement).not.toBe(document.body);
});

it('says in the letter editor that the details changed and how to use the new ones', async () => {
  const review = structuredClone(draftFixture().review);
  review.draft.request.kind = 'letter';
  review.draft.contactDetails = { ...block, name: 'Other Example' };
  const root = document.body.appendChild(document.createElement('main'));
  const page = mountCampaignLetterEditor(root, { original: review, editable: false, onBack: vi.fn(),
    contactDetails: { read: async () => saved() } });
  cleanup.push(page.dispose);
  await flush();
  expect(root.textContent).toContain(changed);
  expect(root.textContent).toContain('To use them, go back to document preparation and prepare the letter again.');
});
