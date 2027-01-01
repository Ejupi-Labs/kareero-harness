// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { createLocalLetterDisclosure, type LocalLetterProposal, type LocalLetterReadiness } from './local-letter-disclosure';

const provided = {
  filename: 'work-log.txt', fileVersionId: '01234567-89ab-4cde-8123-456789abcdef',
  firstLine: 3, lastLine: 4, firstCharacter: 17,
  text: 'Équipe de Genève\n<strong>Exact wording</strong>',
};
const nativeSettings = '{"max_tokens":512,"n":1,"stream":false,"temperature":0}';
const nativeResponseFormat = JSON.stringify({
  json_schema: {
    name: 'local_vacancy_letter',
    schema: {
      additionalProperties: false,
      properties: {
        locale: { const: 'fr-CH' },
        units: {
          items: {
            additionalProperties: false,
            properties: {
              literalQuotes: { items: { type: 'string' }, type: 'array' },
              role: { enum: ['opening', 'development', 'closing'] },
              sourceLabels: { items: { type: 'string' }, type: 'array' },
              text: { minLength: 1, type: 'string' },
            },
            required: ['role', 'text', 'sourceLabels', 'literalQuotes'],
            type: 'object',
          },
          maxItems: 8, minItems: 3, type: 'array',
        },
      },
      required: ['locale', 'units'],
      type: 'object',
    },
    strict: true,
  },
  type: 'json_schema',
});
const structuredSource = {
  route: 'Campaign', goalTitle: 'Synthetic hardware goal', vacancyTitle: 'Senior Firmware Engineer',
  employer: 'Example employer', officialIdentity: { authority: 'greenhouse', tenant: 'synthetic', postingId: '4201' },
} as const;

const proposal: LocalLetterProposal = {
  applicant: 'Synthetic applicant', source: structuredSource,
  model: 'Synthetic local model', receivingProgram: 'llama.cpp', destination: '127.0.0.1:8123',
  language: 'fr-CH',
  providedSource: { ...provided, lastCharacter: provided.firstCharacter + Array.from(provided.text).length - 1 },
  units: [
    { label: 'Instructions', text: 'Use only these facts and write in Swiss French.' },
    { label: 'fact-1', text: 'Validated circuit boards.' },
    { label: 'provided-1', text: 'Équipe de Genève\n<strong>Exact wording</strong>' },
    { label: 'targetLocale', text: 'fr-CH' },
    { label: 'vacancy-title', text: 'Senior Firmware Engineer' },
    { label: 'employer', text: 'Example employer' },
    { label: 'posting-text', text: 'Board validation is required.' },
    { label: 'Response format', text: nativeResponseFormat },
    { label: 'Generation settings', text: nativeSettings },
  ],
};

const mountedViews: ReturnType<typeof createLocalLetterDisclosure>[] = [];

function setup(readiness: LocalLetterReadiness) {
  const root = document.createElement('main');
  const otherControl = document.createElement('button');
  otherControl.textContent = 'Other goal control';
  document.body.append(root, otherControl);
  const fields = document.createElement('input');
  fields.setAttribute('aria-label', 'Letter language');
  const deterministic = document.createElement('button');
  deterministic.textContent = 'Review draft text';
  document.body.append(fields, deterministic);
  const checkModel = vi.fn(async (): Promise<LocalLetterReadiness> => 'ready');
  const readDisclosure = vi.fn(async (): Promise<unknown> => ({ outcome: 'available', proposal }));
  const onEnrollment = vi.fn();
  const onChooseModel = vi.fn();
  const onReselectApplicantOrVacancy = vi.fn(() => otherControl.focus());
  const onChangeInputs = vi.fn(() => fields.focus());
  const onContinueWithoutModel = vi.fn(() => deterministic.focus());
  const view = createLocalLetterDisclosure({ readiness, checkModel, readDisclosure, onEnrollment, onChooseModel,
    onChangeInputs, onContinueWithoutModel, onReselectApplicantOrVacancy });
  view.mount(root);
  mountedViews.push(view);
  function control(label: string) {
    const found = [...root.querySelectorAll('button')]
      .find(button => button.textContent === label && !button.closest('[hidden]'));
    if (!found) throw new Error('Missing visible control ' + label);
    return found;
  }
  function click(label: string) {
    const button = control(label);
    button.focus();
    button.click();
  }
  const status = root.querySelector('[role=status]')!;
  return { root, view, status, otherControl, fields, deterministic, click, control, checkModel, readDisclosure,
    onEnrollment, onChooseModel, onChangeInputs, onContinueWithoutModel, onReselectApplicantOrVacancy };
}

afterEach(() => {
  for (const view of mountedViews.splice(0)) view.dispose();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  document.getSelection()?.removeAllRanges();
  document.documentElement.scrollTop = 0;
  document.body.replaceChildren();
});

describe('controlled local letter disclosure', () => {
  it.each([
    ['enrollment', 'Finish applicant setup', 'Open applicant setup', 'onEnrollment'],
    ['selection', 'The current applicant or vacancy selection changed', 'Select applicant and vacancy again', 'onReselectApplicantOrVacancy'],
    ['capacity', 'Change inputs to reduce it', 'Change inputs', 'onChangeInputs'],
    ['modelChoice', 'Choose a local model for this letter', 'Choose a local model', 'onChooseModel'],
    ['modelProof', 'The current local model is unverified', 'Choose a local model', 'onChooseModel'],
    ['inputs', 'The vacancy or selected evidence needs review', 'Change inputs', 'onChangeInputs'],
  ] as const)('names the %s hold and links to the appropriate action and deterministic return',
    (reason, summary, action, callback) => {
      const fixture = setup(reason);
      const entry = fixture.control('Draft with a local model');
      expect(entry.getAttribute('aria-describedby')).toBe(fixture.status.id);
      expect(entry.getAttribute('aria-disabled')).toBe('true');
      expect(fixture.status.textContent).toContain(summary);
      fixture.click('Draft with a local model');
      expect(document.activeElement).toBe(entry);
      fixture.click(action);
      expect(fixture[callback]).toHaveBeenCalledOnce();
      fixture.click('Continue without a model');
      expect(document.activeElement).toBe(fixture.deterministic);
      expect(fixture.readDisclosure).not.toHaveBeenCalled();
      expect(fixture.checkModel).not.toHaveBeenCalled();
    });

  it('lets Check and reselection restore readiness without opening or approving a disclosure', async () => {
    const fixture = setup('modelProof');
    fixture.click('Check local model');
    await vi.waitFor(() => expect(fixture.checkModel).toHaveBeenCalledOnce());
    expect(document.activeElement).toBe(fixture.control('Draft with a local model'));
    expect(fixture.root.querySelector('h2')).toBeNull();
    fixture.view.setReadiness('modelChoice');
    fixture.click('Choose a local model');
    fixture.view.setReadiness('ready');
    expect(fixture.readDisclosure).not.toHaveBeenCalled();
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.root.querySelector('h2')?.textContent).toBe('Review local model input'));
    expect(fixture.readDisclosure).toHaveBeenCalledOnce();
  });

  it('opens the exact ordered input, keeps approval held and offers distinct keyboard returns', async () => {
    const unexpectedTransport = vi.fn();
    vi.stubGlobal('fetch', unexpectedTransport);
    const fixture = setup('ready');
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Review local model input'));
    const manifest = fixture.root.querySelector<HTMLOListElement>('ol[aria-label="Complete input for this letter"]')!;
    expect([...manifest.querySelectorAll('li')].map(item => [item.querySelector('h3')?.textContent, item.querySelector('p')?.textContent]))
      .toEqual(proposal.units.map(unit => [unit.label, unit.text]));
    expect(manifest.querySelector('strong')).toBeNull();
    expect(manifest.tabIndex).toBe(0);
    manifest.focus();
    expect(document.activeElement).toBe(manifest);

    const approval = fixture.control('Ask this local model to draft');
    expect(approval.getAttribute('aria-disabled')).toBe('true');
    const description = approval.getAttribute('aria-describedby')!.split(' ')
      .map(id => document.getElementById(id)?.textContent).join(' ');
    for (const context of [proposal.applicant, proposal.source.vacancyTitle, proposal.source.employer,
      proposal.source.goalTitle, proposal.language, proposal.model,
      proposal.receivingProgram, proposal.destination, 'Draft this cover letter', proposal.units.at(-1)!.text]) {
      expect(description).toContain(context);
    }
    const adjacentScope = approval.closest('.feedback')!;
    expect(adjacentScope.textContent).toContain(proposal.applicant);
    expect(adjacentScope.textContent).toContain(proposal.source.vacancyTitle);
    expect(adjacentScope.textContent).toContain(proposal.source.employer);
    expect(adjacentScope.textContent).toContain(proposal.destination);
    expect(adjacentScope.textContent).toContain('Only input review is available here');
    fixture.click('Ask this local model to draft');
    expect(document.activeElement).toBe(approval);
    fixture.click('Change inputs');
    expect(document.activeElement).toBe(fixture.fields);
    expect(fixture.root.querySelector('ol')).toBeNull();
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.root.querySelector('ol')).not.toBeNull());
    fixture.click('Continue without a model');
    expect(document.activeElement).toBe(fixture.deterministic);
    expect(fixture.root.querySelector('ol')).toBeNull();
    expect(fixture.readDisclosure).toHaveBeenCalledTimes(2);
    expect(fixture.checkModel).not.toHaveBeenCalled();
    expect(unexpectedTransport).not.toHaveBeenCalled();
  });

  it('identifies the exact Provided version and inclusive source range beside the literal and focused approval', async () => {
    const fixture = setup('ready');
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.root.querySelector('ol')).toBeTruthy());
    const row = [...fixture.root.querySelectorAll('li')].find(item => item.querySelector('h3')?.textContent === 'provided-1')!;
    expect(row.querySelector('p')?.textContent).toBe(provided.text);
    const description = String(row.querySelector('div')?.textContent);
    expect(description).toContain(provided.filename);
    expect(description).toContain(provided.fileVersionId);
    expect(description).toContain('Lines 3–4, characters 17–' + proposal.providedSource!.lastCharacter);
    const approval = fixture.control('Ask this local model to draft');
    approval.focus();
    expect(approval.closest('.feedback')?.textContent).toContain(description);
    expect(approval.getAttribute('aria-disabled')).toBe('true');
  });

  it.each([
    ['LF between words', 'Été\nprévu', 2],
    ['CRLF between words', 'Été\r\nprévu', 2],
    ['lone CR between words', 'Été\rprévu', 2],
    ['a selected trailing CRLF', 'Été\r\n', 1],
    ['a selection beginning at the LF of a CRLF', '\nrévisé', 2],
    ['consecutive endings and a supplementary character', '🔎\r\n\r\n', 2],
    ['a Unicode paragraph separator in literal text', 'Été\u2029prévu', 1],
  ] as const)('uses the native inclusive lines for %s', async (_name, text, lineCount) => {
    const fixture = setup('ready');
    const source = { ...proposal.providedSource!, text, firstLine: 3, lastLine: 3 + lineCount - 1,
      firstCharacter: 17, lastCharacter: 17 + Array.from(text).length - 1 };
    const units = proposal.units.map(unit => unit.label === 'provided-1' ? { ...unit, text } : unit);
    fixture.readDisclosure.mockResolvedValueOnce({ outcome: 'available', proposal: { ...proposal, units, providedSource: source } });
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.root.querySelector('ol')).toBeTruthy());
    const row = [...fixture.root.querySelectorAll('li')].find(item => item.querySelector('h3')?.textContent === 'provided-1')!;
    expect(row.querySelector('p')?.textContent).toBe(text);
    expect(row.querySelector('div')?.textContent).toContain(lineCount === 1 ? 'Line 3,' : 'Lines 3–4,');
  });

  it('holds a single-line literal claiming extra lines before the review or its approval appears', async () => {
    const fixture = setup('ready');
    const text = 'horaires du matin';
    const source = { ...proposal.providedSource!, text, firstLine: 4, lastLine: 9, firstCharacter: 40, lastCharacter: 56 };
    const units = proposal.units.map(unit => unit.label === 'provided-1' ? { ...unit, text } : unit);
    fixture.readDisclosure.mockResolvedValueOnce({ outcome: 'available', proposal: { ...proposal, units, providedSource: source } });
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.status.textContent).toContain('Change inputs'));
    expect(fixture.root.querySelector('ol')).toBeNull();
    expect(fixture.root.textContent).not.toContain('Ask this local model to draft');
  });

  it.each([
    { ...proposal, providedSource: null },
    { ...proposal, providedSource: { ...proposal.providedSource!, text: 'Changed excerpt' } },
    { ...proposal, providedSource: { ...proposal.providedSource!, firstCharacter: 2 } },
    { ...proposal, units: proposal.units.filter(unit => unit.label !== 'provided-1') },
  ])('holds a literal whose local source or boundaries disagree with the native input', async changed => {
    const fixture = setup('ready');
    fixture.readDisclosure.mockResolvedValueOnce({ outcome: 'available', proposal: changed });
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.status.textContent).toContain('Change inputs'));
    expect(fixture.root.querySelector('ol')).toBeNull();
    expect(fixture.checkModel).not.toHaveBeenCalled();
  });

  it('discards an old pending disclosure after changed inputs even when the displayed state becomes ready again', async () => {
    const fixture = setup('ready');
    let complete!: (result: { outcome: 'available'; proposal: LocalLetterProposal }) => void;
    fixture.readDisclosure.mockImplementationOnce(() => new Promise(resolve => { complete = resolve; }));
    fixture.click('Draft with a local model');
    fixture.view.setReadiness('inputs');
    fixture.view.setReadiness('ready');
    fixture.otherControl.focus();
    complete({ outcome: 'available', proposal });
    await Promise.resolve();
    expect(document.activeElement).toBe(fixture.otherControl);
    expect(fixture.root.querySelector('ol')).toBeNull();

    fixture.click('Draft with a local model');
    fixture.otherControl.focus();
    await Promise.resolve();
    expect(document.activeElement).toBe(fixture.otherControl);
    expect(fixture.root.querySelector('ol')).toBeNull();
  });

  function laterInteraction(fixture: ReturnType<typeof setup>, condition: 'scroll' | 'selection' | 'inactive') {
    if (condition === 'scroll') {
      document.documentElement.scrollTop = 75;
      return () => expect(document.documentElement.scrollTop).toBe(75);
    }
    if (condition === 'selection') {
      const reading = document.createElement('p');
      reading.textContent = 'Text the person is reading';
      fixture.root.append(reading);
      const selection = document.getSelection()!;
      const range = document.createRange();
      range.selectNodeContents(reading);
      selection.removeAllRanges();
      selection.addRange(range);
      return () => expect(selection.toString()).toBe('Text the person is reading');
    }
    const foreground = vi.spyOn(document, 'hasFocus').mockReturnValue(false);
    return () => { expect(document.hasFocus()).toBe(false); foreground.mockRestore(); };
  }

  it.each(['scroll', 'selection', 'inactive'] as const)(
    'leaves a delayed disclosure unopened when the same element has a later %s interaction',
    async condition => {
      const fixture = setup('ready');
      let complete!: (result: { outcome: 'available'; proposal: LocalLetterProposal }) => void;
      fixture.readDisclosure.mockImplementationOnce(() => new Promise(resolve => { complete = resolve; }));
      fixture.click('Draft with a local model');
      const original = document.activeElement;
      const assertLaterInteraction = laterInteraction(fixture, condition);
      complete({ outcome: 'available', proposal });
      await vi.waitFor(() => expect(fixture.status.textContent).toContain('again to open the review'));
      expect(document.activeElement).toBe(original);
      expect(fixture.root.querySelector('ol')).toBeNull();
      assertLaterInteraction();
      fixture.click('Draft with a local model');
      await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Review local model input'));
      expect(fixture.readDisclosure).toHaveBeenCalledTimes(2);
    });

  it.each(['scroll', 'selection', 'inactive'] as const)(
    'does not move late Check focus after %s with the Check element still active', async condition => {
      const fixture = setup('modelProof');
      let complete!: (result: LocalLetterReadiness) => void;
      fixture.checkModel.mockImplementationOnce(() => new Promise(resolve => { complete = resolve; }));
      fixture.click('Check local model');
      const original = document.activeElement;
      const assertLaterInteraction = laterInteraction(fixture, condition);
      complete('ready');
      await vi.waitFor(() => expect(fixture.status.textContent).toContain('You can review exactly'));
      expect(document.activeElement).toBe(original);
      expect(fixture.control('Check local model').getAttribute('aria-disabled')).toBe('true');
      assertLaterInteraction();
      fixture.click('Draft with a local model');
      await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Review local model input'));
      expect(fixture.checkModel).toHaveBeenCalledOnce();
    });

  it('keeps a delayed result quiet during selection and copy while preserving selected status text', async () => {
    const fixture = setup('ready');
    let complete!: (result: { outcome: 'available'; proposal: LocalLetterProposal }) => void;
    fixture.readDisclosure.mockImplementationOnce(() => new Promise(resolve => { complete = resolve; }));
    fixture.click('Draft with a local model');
    const before = fixture.status.textContent;
    const selection = document.getSelection()!;
    const range = document.createRange();
    const statusText = fixture.status.firstChild!;
    range.setStart(statusText, 0);
    range.setEnd(statusText, statusText.textContent!.length);
    selection.removeAllRanges();
    selection.addRange(range);
    expect(selection.toString()).toBe(before);
    const announcement = fixture.root.querySelector('[aria-live="polite"]');
    expect(announcement?.textContent).toBe('Reading the selected letter input…');
    document.dispatchEvent(new Event('copy', { bubbles: true }));
    complete({ outcome: 'available', proposal });
    await Promise.resolve();
    expect(announcement?.textContent).toBe('');
    expect(selection.toString()).toBe(before);
    expect(fixture.root.querySelector('ol')).toBeNull();
    const announcements = new MutationObserver(() => { throw new Error('Repeated announcement'); });
    announcements.observe(announcement!, { childList: true });
    const origin = document.activeElement;
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    expect(fixture.status.textContent).toContain('again to open the review');
    expect(document.activeElement).toBe(origin);
    await Promise.resolve();
    expect(announcements.takeRecords()).toEqual([]);
    announcements.disconnect();
  });

  it('rejects a mixed response carrying both a positive proposal and a hold reason', async () => {
    const fixture = setup('ready');
    const mixed = { outcome: 'available' as const, proposal, reason: 'capacity' };
    fixture.readDisclosure.mockResolvedValueOnce(mixed);
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.status.textContent).toContain('Change inputs'));
    expect(fixture.root.querySelector('ol')).toBeNull();
    expect(fixture.root.textContent).not.toContain(proposal.applicant);
  });

  it('does not open or announce a delayed review after scrolling away and back', async () => {
    const fixture = setup('ready');
    let complete!: (result: { outcome: 'available'; proposal: LocalLetterProposal }) => void;
    fixture.readDisclosure.mockImplementationOnce(() => new Promise(resolve => { complete = resolve; }));
    fixture.click('Draft with a local model');
    const announcement = fixture.root.querySelector('[aria-live="polite"]');
    expect(announcement?.textContent).toBe('Reading the selected letter input…');
    document.documentElement.scrollTop = 73;
    document.dispatchEvent(new Event('scroll'));
    document.documentElement.scrollTop = 0;
    document.dispatchEvent(new Event('scroll'));
    complete({ outcome: 'available', proposal });
    await Promise.resolve();
    expect(fixture.root.querySelector('ol')).toBeNull();
    expect(announcement?.textContent).toBe('');
    expect(document.activeElement).toBe(fixture.control('Draft with a local model'));
  });

  it.each(['focus', 'foreground'] as const)(
    'revokes pending Check and Open ownership after %s departs and returns before completion', async departure => {
      const fixture = setup('modelProof');
      const leaveAndReturn = (label: string) => {
        if (departure === 'focus') {
          fixture.otherControl.focus();
          fixture.control(label).focus();
        } else {
          window.dispatchEvent(new Event('blur'));
          window.dispatchEvent(new Event('focus'));
        }
      };
      let finishCheck!: (readiness: LocalLetterReadiness) => void;
      fixture.checkModel.mockImplementationOnce(() => new Promise(resolve => { finishCheck = resolve; }));
      fixture.click('Check local model');
      const check = document.activeElement;
      leaveAndReturn('Check local model');
      finishCheck('ready');
      await vi.waitFor(() => expect(fixture.status.textContent).toContain('You can review exactly'));
      expect(document.activeElement).toBe(check);
      expect(fixture.control('Check local model').getAttribute('aria-disabled')).toBe('true');

      let finishOpen!: (result: { outcome: 'available'; proposal: LocalLetterProposal }) => void;
      fixture.readDisclosure.mockImplementationOnce(() => new Promise(resolve => { finishOpen = resolve; }));
      fixture.click('Draft with a local model');
      const open = document.activeElement;
      leaveAndReturn('Draft with a local model');
      finishOpen({ outcome: 'available', proposal });
      await vi.waitFor(() => expect(fixture.status.textContent).toContain('again to open the review'));
      expect(document.activeElement).toBe(open);
      expect(fixture.root.querySelector('ol')).toBeNull();

      fixture.click('Draft with a local model');
      await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Review local model input'));
      expect(fixture.readDisclosure).toHaveBeenCalledTimes(2);
    });

  it('keeps later useful focus when readiness changes or Check finishes with another control focused', async () => {
    const fixture = setup('modelProof');
    let complete!: (result: LocalLetterReadiness) => void;
    fixture.checkModel.mockImplementationOnce(() => new Promise(resolve => { complete = resolve; }));
    fixture.click('Check local model');
    const otherAction = fixture.control('Continue without a model');
    otherAction.focus();
    complete('ready');
    await vi.waitFor(() => expect(fixture.status.textContent).toContain('You can review exactly'));
    expect(document.activeElement).toBe(otherAction);
    fixture.view.setReadiness('modelChoice');
    const oldChoice = fixture.control('Choose a local model');
    oldChoice.focus();
    fixture.view.setReadiness('enrollment');
    expect(document.activeElement).toBe(oldChoice);
    expect(oldChoice.hidden).toBe(false);
    expect(oldChoice.getAttribute('aria-disabled')).toBe('true');
    for (const readiness of ['enrollment', 'inputs', 'modelChoice', 'enrollment'] as const) {
      fixture.view.setReadiness(readiness);
      expect(document.activeElement).toBe(oldChoice);
      expect(oldChoice.hidden).toBe(false);
      expect(oldChoice.getAttribute('aria-disabled')).toBe('true');
    }
    fixture.click('Choose a local model');
    expect(fixture.onChooseModel).not.toHaveBeenCalled();
    fixture.click('Open applicant setup');
    expect(fixture.onEnrollment).toHaveBeenCalledOnce();
    expect(fixture.readDisclosure).not.toHaveBeenCalled();
    expect(oldChoice.hidden).toBe(true);
  });

  it('keeps refusal discoverable and does not reopen a detached review', async () => {
    const fixture = setup('ready');
    fixture.readDisclosure.mockRejectedValueOnce(new Error('local reader unavailable'));
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.status.textContent).toContain('The vacancy or selected evidence needs review'));
    expect(fixture.root.querySelector('ol')).toBeNull();
    fixture.view.setReadiness('ready');
    fixture.click('Draft with a local model');
    fixture.view.dispose();
    fixture.otherControl.focus();
    await Promise.resolve();
    expect(document.activeElement).toBe(fixture.otherControl);
    expect(fixture.root.childElementCount).toBe(0);
  });
});

describe('current measured letter review', () => {
  it.each(['Instructions', 'vacancy-title', 'employer', 'fact-1'])('withholds a blank %s unit', async label => {
    const fixture = setup('ready');
    const units = proposal.units.map(unit => unit.label === label ? { ...unit, text: '   ' } : unit);
    fixture.readDisclosure.mockResolvedValueOnce({ outcome: 'available', proposal: { ...proposal, units } });
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.status.textContent).toContain('Change inputs'));
    expect(fixture.root.querySelector('ol')).toBeNull();
  });

  it.each([
    ['Response format', '{"type":"json_schema"}'],
    ['Response format', nativeResponseFormat.replace('fr-CH', 'de-CH')],
    ['Response format', nativeResponseFormat.replace('"minItems":3', '"minItems":1')],
    ['Response format', nativeResponseFormat.replace('"strict":true', '"strict":false')],
    ['Generation settings', 'invalid'],
    ['Generation settings', nativeSettings.replace('512', '4096')],
    ['Generation settings', nativeSettings.replace('512', '"512"')],
    ['Generation settings', nativeSettings.replace('"n":1', '"n":2')],
  ])('withholds a contradictory %s', async (label, text) => {
    const fixture = setup('ready');
    const units = proposal.units.map(unit => unit.label === label ? { ...unit, text } : unit);
    fixture.readDisclosure.mockResolvedValueOnce({ outcome: 'available', proposal: { ...proposal, units } });
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.status.textContent).toContain('Change inputs'));
    expect(fixture.root.querySelector('ol')).toBeNull();
  });

  it('withholds an empty posting span but keeps a selected whitespace span verbatim', async () => {
    const fixture = setup('ready');
    const changePosting = (text: string) => proposal.units.map(unit => unit.label === 'posting-text' ? { ...unit, text } : unit);
    fixture.readDisclosure.mockResolvedValueOnce({ outcome: 'available', proposal: { ...proposal, units: changePosting('') } });
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.status.textContent).toContain('Change inputs'));
    fixture.view.setReadiness('ready');
    fixture.readDisclosure.mockResolvedValueOnce({ outcome: 'available', proposal: { ...proposal, units: changePosting('  ') } });
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.root.querySelector('ol')).toBeTruthy());
    const posting = [...fixture.root.querySelectorAll('li')].find(item => item.querySelector('h3')?.textContent === 'posting-text');
    expect(posting?.querySelector('p')?.textContent).toBe('  ');
  });

  it('requires a string Provided version even when an array coerces to the same UUID', async () => {
    const fixture = setup('ready');
    const providedSource = { ...proposal.providedSource, fileVersionId: [provided.fileVersionId] };
    fixture.readDisclosure.mockResolvedValueOnce({ outcome: 'available', proposal: { ...proposal, providedSource } });
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.status.textContent).toContain('Change inputs'));
    expect(fixture.root.querySelector('ol')).toBeNull();
  });

  it.each([{ outcome: 'available', proposal }, { outcome: 'capacity' }])(
    'retires a pending $outcome on remount even when the new Open is focused', async reply => {
      const fixture = setup('ready');
      let complete!: (value: unknown) => void;
      fixture.readDisclosure.mockImplementationOnce(() => new Promise(resolve => { complete = resolve; }));
      fixture.click('Draft with a local model');
      const oldFallback = fixture.control('Continue without a model');
      const next = document.createElement('main');
      document.body.append(next);
      fixture.view.mount(next);
      const newOpen = next.querySelector<HTMLButtonElement>('[data-disclosure-action=open]')!;
      newOpen.focus();
      complete(reply);
      await Promise.resolve();
      expect(next.querySelector('ol')).toBeNull();
      expect(next.querySelector('[role=status]')?.textContent).toContain('You can review exactly');
      oldFallback.click();
      expect(fixture.onContinueWithoutModel).not.toHaveBeenCalled();
    },
  );

  it('retires resolved review content and callbacks after remount, readiness change, or disposal', async () => {
    const fixture = setup('ready');
    const next = document.createElement('main');
    document.body.append(next);
    let host = fixture.root;
    for (const retire of [() => fixture.view.mount(next), () => fixture.view.setReadiness('ready'), () => fixture.view.dispose()]) {
      const open = host.querySelector<HTMLButtonElement>('[data-disclosure-action=open]')!;
      open.focus();
      open.click();
      await vi.waitFor(() => expect(host.querySelector('ol')).toBeTruthy());
      const fallback = [...host.querySelectorAll('button')].find(button =>
        button.textContent === 'Continue without a model' && !button.closest('[hidden]'))!;
      const oldHost = host;
      retire();
      expect(oldHost.querySelector('ol')).toBeNull();
      expect(next.querySelector('ol')).toBeNull();
      fallback.click();
      expect(fixture.onContinueWithoutModel).not.toHaveBeenCalled();
      host = next;
    }
  });

  it.each(['wheel', 'scroll', 'focus', 'selection', 'copy'] as const)(
    'preserves later %s before the approval summary can change scroll', async interaction => {
      const fixture = setup('ready');
      fixture.click('Draft with a local model');
      await vi.waitFor(() => expect(fixture.root.querySelector('ol')).toBeTruthy());
      const approval = fixture.control('Ask this local model to draft');
      const summary = fixture.root.querySelector<HTMLElement>('.local-letter-approval-summary')!;
      const callbacks: FrameRequestCallback[] = [];
      vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => callbacks.push(callback));
      summary.scrollIntoView = vi.fn();
      const scroll = vi.spyOn(window, 'scrollBy').mockImplementation(() => {});
      vi.spyOn(approval, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, 300, 120, 45));
      vi.spyOn(summary, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, -24, 160, 100));
      const manifest = fixture.root.querySelector('ol')!;
      approval.focus();
      if (interaction === 'focus') {
        fixture.otherControl.focus();
        approval.focus();
      } else if (interaction === 'selection') {
        document.getSelection()!.selectAllChildren(manifest);
        document.dispatchEvent(new Event('selectionchange'));
      } else {
        approval.dispatchEvent(new Event(interaction, { bubbles: true }));
      }
      callbacks[0](10);
      expect(summary.scrollIntoView).not.toHaveBeenCalled();
      expect(scroll).not.toHaveBeenCalled();
      expect(document.activeElement).toBe(approval);
    },
  );
});


it('labels exact vacancy and employer separately from the other native attribution', async () => {
  const fixture = setup('ready');
  fixture.readDisclosure.mockResolvedValueOnce({ outcome: 'available', proposal: { ...proposal, source: structuredSource } });
  fixture.click('Draft with a local model');
  await vi.waitFor(() => expect(fixture.root.querySelector('ol')).toBeTruthy());
  const rows = [...fixture.root.querySelectorAll('p')].map(row => [row.querySelector('strong')?.textContent, row.querySelector('bdi')?.textContent]);
  expect(rows).toContainEqual(['Vacancy', structuredSource.vacancyTitle]);
  expect(rows).toContainEqual(['Employer', structuredSource.employer]);
  expect(fixture.root.textContent).toContain('greenhouse / synthetic / 4201');
});

it('holds the earlier joined attribution even when all other fields are current', async () => {
  const fixture = setup('ready');
  const source = 'Campaign · Synthetic hardware goal · Senior Firmware Engineer · Example employer · greenhouse / synthetic / 4201';
  fixture.readDisclosure.mockResolvedValueOnce({ outcome: 'available', proposal: { ...proposal, source } });
  fixture.click('Draft with a local model');
  await vi.waitFor(() => expect(fixture.status.textContent).toContain('Change inputs'));
  expect(fixture.root.querySelector('ol')).toBeNull();
  expect(fixture.root.textContent).not.toContain('Example employer');
});

describe('current visit feedback and Provided positions', () => {
  it('holds a line whose first absolute Unicode position cannot have reached it', async () => {
    const fixture = setup('ready');
    const source = { ...proposal.providedSource!, firstLine: 30, lastLine: 31 };
    fixture.readDisclosure.mockResolvedValueOnce({ outcome: 'available', proposal: { ...proposal, providedSource: source } });
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.status.textContent).toContain('Change inputs'));
    expect(fixture.root.querySelector('ol')).toBeNull();
  });

  it.each(['\n', '\r', '\r\n'])('keeps exact lines and Unicode positions through %j', async separator => {
    const fixture = setup('ready');
    const text = `🔎${separator}Été`;
    const firstLine = 3;
    const firstCharacter = Array.from(separator.repeat(2)).length + 1;
    const source = { ...proposal.providedSource!, text, firstLine, lastLine: 4, firstCharacter,
      lastCharacter: firstCharacter + Array.from(text).length - 1 };
    const units = proposal.units.map(unit => unit.label === 'provided-1' ? { ...unit, text } : unit);
    fixture.readDisclosure.mockResolvedValueOnce({ outcome: 'available', proposal: { ...proposal, units, providedSource: source } });
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.root.querySelector('ol')).toBeTruthy());
    expect(fixture.root.textContent).toContain(`Lines 3–4, characters ${firstCharacter}–${source.lastCharacter}`);
    expect(fixture.root.textContent).toContain(text);
  });

  it('keeps all reconnected entry controls inert after their mount is retired', async () => {
    const fixture = setup('ready');
    const section = fixture.root.firstElementChild!;
    const open = fixture.control('Draft with a local model');
    const fallback = fixture.control('Continue without a model');
    const current = document.body.appendChild(document.createElement('main'));
    fixture.view.mount(current);
    fixture.root.append(section);
    fallback.click();
    open.focus();
    open.click();
    await Promise.resolve();
    expect(fixture.onContinueWithoutModel).not.toHaveBeenCalled();
    expect(fixture.readDisclosure).not.toHaveBeenCalled();
    expect(fixture.root.querySelector('ol')).toBeNull();
    expect(current.querySelector('ol')).toBeNull();
  });

  it('retires reconnected Check and model choice handlers as well as an obsolete review', async () => {
    const fixture = setup('modelProof');
    const section = fixture.root.firstElementChild!;
    const check = fixture.control('Check local model');
    const choose = fixture.control('Choose a local model');
    const current = document.body.appendChild(document.createElement('main'));
    fixture.view.mount(current);
    fixture.root.append(section);
    check.click();
    choose.click();
    expect(fixture.checkModel).not.toHaveBeenCalled();
    expect(fixture.onChooseModel).not.toHaveBeenCalled();
  });

  it('retires a previous review action even if its old group is attached to the current section', async () => {
    const fixture = setup('ready');
    fixture.click('Draft with a local model');
    await vi.waitFor(() => expect(fixture.root.querySelector('ol')).toBeTruthy());
    const approval = fixture.control('Ask this local model to draft');
    const change = fixture.control('Change inputs');
    const fallback = fixture.control('Continue without a model');
    const group = approval.closest('.feedback')!;
    fixture.view.setReadiness('ready');
    fixture.root.firstElementChild!.append(group);
    const paint = vi.spyOn(window, 'requestAnimationFrame');
    approval.focus();
    change.click();
    fallback.click();
    expect(paint).not.toHaveBeenCalled();
    expect(fixture.onChangeInputs).not.toHaveBeenCalled();
    expect(fixture.onContinueWithoutModel).not.toHaveBeenCalled();
  });

  it('clears reading progress as the focused heading takes over the successful review', async () => {
    const fixture = setup('ready');
    fixture.click('Draft with a local model');
    const live = fixture.root.querySelector('[aria-live="polite"]')!;
    expect(live.textContent).toContain('Reading the selected letter input');
    await vi.waitFor(() => expect(fixture.root.querySelector('ol')).toBeTruthy());
    expect(live.textContent).toBe('');
    expect(document.activeElement?.textContent).toBe('Review local model input');
  });

  it('clears old Check progress on readiness reset and leaves newer reading live until it settles', async () => {
    const fixture = setup('modelProof');
    let checked!: (value: LocalLetterReadiness) => void;
    let read!: (value: unknown) => void;
    fixture.checkModel.mockImplementationOnce(() => new Promise(resolve => { checked = resolve; }));
    fixture.readDisclosure.mockImplementationOnce(() => new Promise(resolve => { read = resolve; }));
    const live = fixture.root.querySelector('[aria-live="polite"]')!;
    fixture.click('Check local model');
    expect(live.textContent).toContain('Checking the selected local model');
    fixture.view.setReadiness('ready');
    expect(live.textContent).toBe('');
    fixture.click('Draft with a local model');
    checked('modelProof');
    await Promise.resolve();
    expect(live.textContent).toBe('Reading the selected letter input…');
    read({ outcome: 'capacity' });
    await Promise.resolve();
    expect(live.textContent).toBe(fixture.status.textContent);
    expect(live.textContent).toContain('Change inputs to reduce it');
  });

  it('retiring a focused Check control leaves the newer reading prompt visible', async () => {
    const fixture = setup('modelProof');
    let checked!: (value: LocalLetterReadiness) => void;
    fixture.checkModel.mockImplementationOnce(() => new Promise(resolve => { checked = resolve; }));
    fixture.readDisclosure.mockImplementationOnce(() => new Promise(() => {}));
    fixture.click('Check local model');
    document.dispatchEvent(new Event('copy', { bubbles: true }));
    checked('ready');
    await Promise.resolve();
    expect(document.activeElement).toBe(fixture.control('Check local model'));
    fixture.click('Draft with a local model');
    await Promise.resolve();
    expect(fixture.status.textContent).toBe('Reading the selected letter input…');
    expect(fixture.root.querySelector('[aria-live="polite"]')?.textContent).toBe(fixture.status.textContent);
  });
});

describe('current completed letter feedback', () => {
  const holds = ['enrollment', 'selection', 'modelChoice', 'modelProof', 'inputs', 'capacity'] as const;

  function openHold(outcome: typeof holds[number]) {
    const fixture = setup('ready');
    const live = fixture.root.querySelector('[aria-live="polite"]')!;
    fixture.readDisclosure.mockResolvedValueOnce({ outcome });
    fixture.click('Draft with a local model');
    return { ...fixture, live };
  }

  it.each(holds.flatMap(held => [
    { held, next: 'ready' }, { held, next: held === 'capacity' ? 'modelProof' : 'capacity' },
  ] as const))('silently retires $held when readiness becomes $next', async ({ held, next }) => {
    const fixture = openHold(held);
    await Promise.resolve();
    const previous = fixture.status.textContent;
    expect(previous?.length).toBeGreaterThan(0);
    expect(fixture.live.textContent).toBe(previous);
    fixture.view.setReadiness(next);
    expect(fixture.live.textContent).toBe('');
    expect(fixture.status.textContent).not.toBe(previous);
    expect(fixture.readDisclosure.mock.calls.length).toBe(1);
  });

  it.each([
    ['enrollment', 'Open applicant setup', 'onEnrollment'],
    ['selection', 'Select applicant and vacancy again', 'onReselectApplicantOrVacancy'],
    ['modelChoice', 'Choose a local model', 'onChooseModel'],
    ['modelProof', 'Choose a local model', 'onChooseModel'],
    ['inputs', 'Change inputs', 'onChangeInputs'],
    ['capacity', 'Change inputs', 'onChangeInputs'],
  ] as const)('retires %s after its recovery control updates readiness', async (held, action, callback) => {
    const fixture = openHold(held);
    await Promise.resolve();
    expect(fixture.live.textContent).toBe(fixture.status.textContent);
    fixture[callback].mockImplementation(() => fixture.view.setReadiness('ready'));
    fixture.click(action);
    expect(fixture[callback].mock.calls.length).toBe(1);
    expect(fixture.status.textContent).toContain('You can review exactly');
    expect(fixture.live.textContent).toBe('');
    expect(fixture.root.querySelector('ol')).toBeNull();
    expect(fixture.readDisclosure.mock.calls.length).toBe(1);
  });

  it('keeps an unchanged hold without replacing its live text or replaying it on return', async () => {
    const fixture = openHold('capacity');
    await Promise.resolve();
    const previous = fixture.status.textContent;
    const node = fixture.live.firstChild;
    expect(previous?.length).toBeGreaterThan(0);
    expect(fixture.live.textContent).toBe(previous);
    const observed = new MutationObserver(() => {});
    observed.observe(fixture.live, { childList: true, characterData: true, subtree: true });
    fixture.view.setReadiness('capacity');
    fixture.click('Change inputs');
    expect(fixture.status.textContent).toBe(previous);
    expect(fixture.live.textContent).toBe(previous);
    expect(fixture.live.firstChild === node).toBe(true);
    expect(observed.takeRecords().length).toBe(0);
    observed.disconnect();
    expect(document.activeElement === fixture.fields).toBe(true);
  });

  it('retires a completed decision while preserving selected visible status text', async () => {
    const fixture = openHold('capacity');
    await Promise.resolve();
    const previous = fixture.status.textContent;
    expect(fixture.live.textContent).toBe(previous);
    const selection = document.getSelection()!;
    selection.selectAllChildren(fixture.status);
    fixture.view.setReadiness('modelChoice');
    expect(fixture.live.textContent).toBe('');
    expect(fixture.status.textContent).toBe(previous);
    expect(selection.toString()).toBe(previous);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    expect(fixture.status.textContent).toContain('Choose a local model');
    expect(fixture.live.textContent).toBe('');
  });

  it('keeps newer Check feedback current when a retired Open completes', async () => {
    const fixture = openHold('capacity');
    await Promise.resolve();
    let read!: (reply: unknown) => void;
    let checked!: (reply: LocalLetterReadiness) => void;
    fixture.readDisclosure.mockImplementationOnce(() => new Promise(resolve => { read = resolve; }));
    fixture.checkModel.mockImplementationOnce(() => new Promise(resolve => { checked = resolve; }));
    fixture.view.setReadiness('ready');
    fixture.click('Draft with a local model');
    expect(fixture.live.textContent).toBe('Reading the selected letter input…');
    fixture.view.setReadiness('modelProof');
    expect(fixture.live.textContent).toBe('');
    fixture.click('Check local model');
    const checking = fixture.status.textContent;
    expect(checking).toContain('Checking the selected local model');
    read({ outcome: 'inputs' });
    await Promise.resolve();
    expect(fixture.status.textContent).toBe(checking);
    expect(fixture.live.textContent).toBe(checking);
    checked('ready');
    await Promise.resolve();
    expect(fixture.status.textContent).toContain('You can review exactly');
    expect(fixture.live.textContent).toBe('');
    expect(fixture.root.querySelector('ol')).toBeNull();
  });

  it('clears a completed decision on disposal even if its old section is reconnected', async () => {
    const fixture = openHold('inputs');
    await Promise.resolve();
    expect(fixture.live.textContent).toBe(fixture.status.textContent);
    const old = fixture.root.firstElementChild!;
    fixture.view.dispose();
    fixture.root.append(old);
    expect(fixture.live.textContent).toBe('');
  });
});

it.each([
  { ...structuredSource, route: 'unknown' },
  { ...structuredSource, goalTitle: '' },
  { ...structuredSource, vacancyTitle: 42 },
  { ...structuredSource, employer: '  ' },
  { ...structuredSource, privateProfile: 'excluded' },
  { ...structuredSource, officialIdentity: { authority: 'greenhouse', tenant: 'synthetic' } },
  { ...structuredSource, officialIdentity: { ...structuredSource.officialIdentity, postingId: ['4201'] } },
  { ...structuredSource, officialIdentity: { ...structuredSource.officialIdentity, root: '/excluded' } },
])('withholds an invalid structured attribution', async source => {
  const fixture = setup('ready');
  fixture.readDisclosure.mockResolvedValueOnce({ outcome: 'available', proposal: { ...proposal, source } });
  fixture.click('Draft with a local model');
  await vi.waitFor(() => expect(fixture.status.textContent).toContain('Change inputs'));
  expect(fixture.root.querySelector('ol')).toBeNull();
  expect(fixture.root.textContent).not.toContain('excluded');
});

// Answers as the native code gives them. Its own tests fail when these are no longer what it answers.
const recordedAnswers = (name: string): string =>
  readFileSync(`${process.cwd()}/src-tauri/tests/fixtures/local-letter-answers/${name}`, 'utf8');

// A reply which is already there is handled before the next timer, so no check has to be polled.
const replyHandled = (): Promise<void> => new Promise(resolve => setTimeout(resolve));

it.each(['Campaign', 'Panta'])('holds each crossed native title and employer in either direction of a %s joined-label collision', async route => {
  const cases: Record<string, { answer: string; request: string }> =
    JSON.parse(recordedAnswers('collisions.json'));
  expect(Object.keys(cases)).toHaveLength(8);
  for (const pair of [1, 2]) {
    const entries = [1, 2].map(variant => {
      const native = cases[`${route}-${pair}-${variant}`];
      const reply: { outcome: 'available'; proposal: LocalLetterProposal } = JSON.parse(native.answer);
      const parsed = JSON.parse(native.request);
      expect(reply.outcome).toBe('available');
      expect(reply.proposal.source.route).toBe(route);
      expect(reply.proposal.source.goalTitle).toBe('Recherche · Développement');
      expect(reply.proposal.source.officialIdentity).toEqual({ authority: 'greenhouse', tenant: 'synthetic', postingId: '42' });
      const vacancy = JSON.parse(parsed.messages[1].content).vacancy;
      expect(vacancy[0]).toEqual({ label: 'vacancy-title', text: reply.proposal.source.vacancyTitle });
      expect(vacancy[1]).toEqual({ label: 'employer', text: reply.proposal.source.employer });
      return { reply, body: native.request };
    });
    const [first, second] = entries;
    const join = ({ reply: { proposal: { source } } }: typeof first) => [source.vacancyTitle, source.employer].join(' · ');
    expect(join(first)).toBe(join(second));
    expect(first.body).not.toBe(second.body);
    for (const [current, alternate] of [[first, second], [second, first]]) {
      const fixture = setup('ready');
      const valid = current.reply.proposal;
      const alternateSource = alternate.reply.proposal.source;
      fixture.readDisclosure.mockResolvedValueOnce(current.reply);
      fixture.click('Draft with a local model');
      await replyHandled();
      expect(fixture.root.querySelector('ol')).toBeTruthy();
      const labels = [...fixture.root.querySelectorAll('p')].map(row => [row.querySelector('strong')?.textContent, row.querySelector('bdi')?.textContent]);
      expect(labels).toContainEqual(['Vacancy', valid.source.vacancyTitle]);
      expect(labels).toContainEqual(['Employer', valid.source.employer]);
      for (const fields of [['vacancyTitle'], ['employer'], ['vacancyTitle', 'employer']] as const) {
        const crossedSource = { ...valid.source };
        for (const field of fields) crossedSource[field] = alternateSource[field];
        const crossedUnits = valid.units.map(unit => {
          if (unit.label === 'vacancy-title' && fields.some(field => field === 'vacancyTitle')) {
            return { ...unit, text: alternateSource.vacancyTitle };
          }
          if (unit.label === 'employer' && fields.some(field => field === 'employer')) {
            return { ...unit, text: alternateSource.employer };
          }
          return unit;
        });
        for (const crossed of [{ ...valid, source: crossedSource }, { ...valid, units: crossedUnits }]) {
          fixture.view.setReadiness('ready');
          fixture.readDisclosure.mockResolvedValueOnce({ outcome: 'available', proposal: crossed });
          fixture.click('Draft with a local model');
          await replyHandled();
          expect(fixture.status.textContent).toContain('Change inputs');
          expect(fixture.root.querySelector('ol')).toBeNull();
          expect(fixture.root.textContent).not.toContain('Synthetic applicant');
        }
      }
      fixture.view.dispose();
    }
  }
});

it('renders the original serialized native answers and exact ordered request units', async () => {
  const cases: Record<string, { answer: string; request?: string }> =
    JSON.parse(recordedAnswers('answers.json'));
  for (const [route, fixtureCase] of Object.entries(cases)) {
    const fixture = setup('ready');
    // Decode the original native result directly. Build the expectation separately from the request.
    const reply = JSON.parse(fixtureCase.answer);
    fixture.readDisclosure.mockResolvedValueOnce(reply);
    fixture.click('Draft with a local model');
    const nativeRequest = fixtureCase.request;
    if (nativeRequest === undefined) {
      await vi.waitFor(() => expect(fixture.control('Draft with a local model').getAttribute('aria-disabled')).toBe('true'));
      expect(reply).toEqual({ outcome: route });
      expect(fixture.root.querySelector('ol')).toBeNull();
      expect(fixture.root.textContent).not.toContain('Synthetic applicant');
      expect(fixture.root.textContent).not.toContain('Selected first.');
      const fallback = fixture.control('Continue without a model');
      fallback.focus();
      fallback.click();
      expect(document.activeElement).toBe(fixture.deterministic);
    } else {
      await vi.waitFor(() => expect(fixture.root.querySelector('h2')?.textContent).toBe('Review local model input'));
      const request = JSON.parse(nativeRequest);
      const payload = JSON.parse(request.messages[1].content);
      const units = [
        { label: 'Instructions', text: request.messages[0].content },
        ...payload.facts,
        ...(payload.providedLiteral ? [payload.providedLiteral] : []),
        { label: 'targetLocale', text: payload.targetLocale },
        ...payload.vacancy,
        { label: 'Response format', text: JSON.stringify(request.response_format) },
        { label: 'Generation settings', text: JSON.stringify({
          max_tokens: request.max_tokens, n: request.n, stream: request.stream, temperature: request.temperature,
        }) },
      ];
      const actual = [...fixture.root.querySelectorAll('ol li')].map(li => ({
        label: li.querySelector('h3')?.textContent, text: li.querySelector('p')?.textContent,
      }));
      expect(actual).toEqual(units);
      expect(payload.targetLocale).toBe('fr-CH');
      expect(request.max_tokens).toBe(512);
      expect(request.response_format.json_schema.strict).toBe(true);
      expect(fixture.root.textContent).not.toContain('Unselected private fact');
      expect(fixture.root.textContent).not.toContain('Unselected words');
      expect(fixture.root.textContent).not.toContain('private-fact-revision');
      if (route === 'genericCampaign') {
        expect(payload.facts).toEqual([]);
        expect(payload.providedLiteral).toBeNull();
      } else {
        expect(payload.providedLiteral.text).toBe('Été 🔎\r\nConseil');
        expect(fixture.root.textContent).toContain('Lines 4–5, characters 26–39 in the file');
      }
      const approval = fixture.control('Ask this local model to draft');
      approval.focus();
      approval.click();
      expect(approval.getAttribute('aria-disabled')).toBe('true');
      expect(document.activeElement).toBe(approval);
      fixture.click('Change inputs');
      expect(document.activeElement).toBe(fixture.fields);
    }
    fixture.view.dispose();
  }
});
