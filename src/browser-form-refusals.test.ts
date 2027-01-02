import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { formRefusal, isFormRefusal, unconfirmedFormCodes, type FormStep } from './browser-form-refusals';

const native = (path: string) => readFileSync('src-tauri/src/' + path + '.rs', 'utf8').split('#[cfg(test)]\nmod ')[0];
const named = (code: string) => [...code.matchAll(/(?:\bnew\(|const UNAVAILABLE: &str = )"([a-z_]+)"/gu)].map(match => match[1]);

/** One function of a file, from its name to its closing bracket at the margin. */
function body(path: string, name: string) {
  const code = native(path);
  const from = code.indexOf('fn ' + name);
  expect(from, name).toBeGreaterThan(-1);
  return code.slice(from, code.indexOf('\n}', from));
}

const delivery = native('goal_agent/companion_delivery');
/** What the installed host may report. Anything else reaches the page as `companion_unavailable`. */
const fromHost = [...body('goal_agent/companion_delivery', 'from_host').matchAll(/=> "([a-z_]+)"/gu)].map(match => match[1]);
/** Saved only after the claim, where every failure becomes `write_outcome_unknown`. */
const afterClaim = ['application_receipt_changed', 'application_receipt_already_saved'];

const vacancy = [...body('campaign/verify/source_check', 'send_hold').matchAll(/Some\("([a-z_]+)"\)/gu)].map(match => match[1]);
const exclusions = [...native('goal_agent/employer_exclusions')
  .matchAll(/const (?:EXCLUDED|UNKNOWN|NEEDS_ANSWER|UNREADABLE): &str = "([a-z_]+)"/gu)].map(match => match[1]);

/** The codes of the form steps, where the native side writes them. */
const stepCodes = [
  ...named(delivery), ...named(native('goal_agent/companion_application')), ...vacancy, ...exclusions,
  ...named(native('goal_agent/material_claim')),
  ...['check_delivery', 'check_application', 'check_other_applications', 'claim_application', 'claim_filled_form']
    .flatMap(name => named(body('goal_agent/history', name))),
  ...[...body('goal_agent/companion_delivery', 'from(stop: HostStop)').matchAll(/=> "([a-z_]+)"/gu)].map(match => match[1]),
].filter(code => !afterClaim.includes(code));
const desktopCodes = [...named(native('companion_delivery_commands')), ...named(native('companion_delivery_commands/application'))];

it('has words for every code which can reach a browser form', () => {
  for (const found of ['unsupported_form', 'application_history_requires_review', 'application_form_changed',
    'chrome_unreached', 'duplicate_application', 'vacancy_check_needed', 'employer_unknown', 'form_needs_person',
    'other_page_attached', 'stale_packet']) expect(stepCodes).toContain(found);
  const shown = new Set([...stepCodes, ...desktopCodes, ...fromHost]);
  const missing = [...shown].filter(code => !isFormRefusal(code, 'open') && !unconfirmedFormCodes.includes(code) &&
    // Only the pairing of the Companion answers with this.
    code !== 'pairing_conflict');
  expect(missing).toEqual([]);
});

it('receives each code of a form step from the host under its own name', () => {
  expect(stepCodes.filter(code => !fromHost.includes(code))).toEqual([]);
});

it('says at every step what did not happen, and never calls an unknown outcome refused', () => {
  const screen = { button: null, reserved: false, checkButton: false, typed: false, email: false, unread: false };
  const steps: FormStep[] = ['inspect', 'open', 'review', 'place', 'submit'];
  for (const code of new Set([...stepCodes, ...desktopCodes])) {
    for (const step of steps) {
      if (!isFormRefusal(code, step)) continue;
      expect(formRefusal({ code, step }, screen), code + ' at ' + step)
        .toMatch(/nothing was (?:filled in|submitted|sent)|sent nothing|did not submit/iu);
    }
  }
  for (const step of steps) {
    for (const code of [...unconfirmedFormCodes, 'a_code_of_tomorrow', undefined]) expect(isFormRefusal(code, step)).toBe(false);
  }
  for (const step of ['place', 'submit'] as const) expect(isFormRefusal('companion_unavailable', step)).toBe(false);
});

const shown = { button: 'Review entries', reserved: false, checkButton: true, typed: false, email: true, unread: false };
const since = { checkedAt: 1, recent: true, found: null, host: 'api.lever.co', sourceUrl: 'https://jobs.lever.co/synthetic' };

it.each(['duplicate_application', 'application_history_requires_review'])(
  'does not advise submitting by hand after %s', code => {
    const sentence = formRefusal({ code, step: 'submit' }, shown);
    expect(sentence).toContain('before you do anything with this form');
    expect(sentence).not.toContain('submit it there yourself');
  });

it.each(['application_form_changed', 'chrome_unreached', 'companion_session_unavailable', 'unsupported_form',
  'form_needs_person'])('asks for a look at the page after %s at submission', code => {
  const sentence = formRefusal({ code, step: 'submit' }, shown);
  expect(sentence).toContain('Kareero did not submit the form and will not submit it. Look at the page in Chrome first.');
  expect(sentence).toContain('only if it was not submitted already');
  expect(sentence).not.toContain('still in your browser');
});

it.each(['changed', 'closed'] as const)('names a posting which a later check found %s', found => {
  const sentence = formRefusal({ code: 'vacancy_check_needed', step: 'review' }, { ...shown, since: { ...since, found } });
  expect(sentence).toContain(found === 'changed' ? 'The posting changed' : 'no longer lists this posting');
  expect(sentence).not.toContain('24 hours');
});

it('names only the buttons which the screen has', () => {
  const old = { code: 'vacancy_check_needed', step: 'review' } as const;
  expect(formRefusal(old, shown)).toContain('Use Check this vacancy again');
  expect(formRefusal(old, { ...shown, checkButton: false })).toContain('Apply on the site yourself.');
  expect(formRefusal(old, { ...shown, checkButton: false })).not.toContain('Check this vacancy again');
  for (const code of ['unsupported_form', 'form_needs_person']) {
    expect(formRefusal({ code, step: 'open' }, shown)).toContain('Review with Gmail');
    expect(formRefusal({ code, step: 'place' }, { ...shown, email: false })).not.toContain('Review with Gmail');
  }
});

const advice = /apply on the site|apply there|submit it there yourself|still want to apply|employer’s (?:own )?(?:site|website)|into your own email|apply on the employer/iu;

it('advises no second application at any step once one is recorded', () => {
  const steps: FormStep[] = ['inspect', 'open', 'review', 'place', 'submit'];
  let checked = 0;
  for (const code of new Set([...stepCodes, ...desktopCodes, 'personal_letter_not_delivered'])) {
    for (const step of steps) {
      if (!isFormRefusal(code, step)) continue;
      for (const button of ['Review entries', null]) {
        for (const checkButton of [true, false]) {
          checked++;
          expect(formRefusal({ code, step }, { ...shown, button, checkButton, email: false, applied: true }), code + ' at ' + step)
            .not.toMatch(advice);
        }
      }
    }
  }
  expect(checked).toBeGreaterThan(100);
});

it.each(['employer_excluded', 'unsupported_form'])('does not ask for a submission by hand after %s once one is recorded', code => {
  const sentence = formRefusal({ code, step: 'submit' }, { ...shown, applied: true });
  expect(sentence).toContain('An application for this job is already recorded, so do not submit it there as well.');
});
