import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { deliveryRefusals } from './delivery-refusals';

/** The native files through which a Gmail review, approval or send can refuse. */
const sources = ['mod', 'types', 'delivery', 'store', 'history', 'material_claim', 'providers', 'tools', 'employer_exclusions']
  .map(name => 'src-tauri/src/goal_agent/' + name + '.rs');

/** The outcome of these is not known, so they read as unconfirmed. */
const unconfirmed = ['store_unavailable', 'write_outcome_unknown'];

/** Codes in those files which only other actions can receive. */
const otherActions = [
  // Lists of applications, automatic approvals and their guarded sender.
  'individual_application_required', 'invalid_batch', 'batch_not_found', 'mail_authority_unavailable', 'employer_exclusions_need_domains',
  // Checking an attempt and saving a follow-up.
  'delivery_not_uncertain', 'delivery_unconfirmed',
  // Model turns.
  'model_changed', 'model_unavailable', 'turn_in_progress',
  // Importing application history.
  'invalid_history_input', 'history_review_changed', 'history_conflict',
  // Changing the excluded employers.
  'employer_exclusion_limit', 'employer_domain_invalid', 'employer_domain_shared',
  // A test fixture.
  'fixture_rollback_completed',
];

const read = (path: string) => readFileSync(path, 'utf8');
const literals = (code: string) => [...code.matchAll(/"([a-z]+(?:_[a-z]+)+|validation)"/gu)].map(match => match[1]);

/** The text from the bracket at `from` to the one which closes it. */
function bracketed(code: string, from: number): string {
  let depth = 0;
  for (let at = from; at < code.length; at++) {
    if ('({'.includes(code[at])) depth++;
    else if (')}'.includes(code[at]) && --depth === 0) return code.slice(from, at + 1);
  }
  throw new Error('Unclosed bracket');
}

/** The codes named in these files, and every place where one is not written out. */
function collect() {
  const codes = new Set<string>();
  const unnamed: string[] = [];
  for (const path of sources) {
    const code = read(path);
    const constants = new Map([...code.matchAll(/const ([A-Z_]+): &str = "([a-z_]+)"/gu)].map(match => [match[1], match[2]]));
    // Only the error's own file builds one as `Self`.
    const builder = path.endsWith('/types.rs') ? 'AgentError|Self' : 'AgentError';
    for (const match of code.matchAll(new RegExp('\\b(?:' + builder + ')::new\\b|\\bcode: (?=")', 'gu'))) {
      const end = match.index + match[0].length;
      if (match[0].startsWith('code')) { codes.add(literals(code.slice(end, code.indexOf('\n', end)))[0]); continue; }
      if (code[end] !== '(') { unnamed.push(path.split('/').at(-1) + ' passed on'); continue; }
      const argument = bracketed(code, end);
      const named = [...literals(argument), ...[...argument.matchAll(/\b[A-Z][A-Z_]+\b/gu)].flatMap(item => constants.get(item[0]) ?? [])];
      if (named.length) named.forEach(item => codes.add(item));
      else unnamed.push(path.split('/').at(-1) + ' ' + argument);
    }
  }
  // The places which pass a code on: each names where its codes are written.
  const check = read('src-tauri/src/campaign/verify/source_check.rs');
  literals(bracketed(check, check.indexOf('{', check.indexOf('fn send_hold')))).forEach(item => codes.add(item));
  const excluded = read('src-tauri/src/goal_agent/employer_exclusions.rs');
  const decide = bracketed(excluded, excluded.indexOf('{', excluded.indexOf('fn decide(')));
  for (const [, name] of decide.matchAll(/(?:Some|then_some)\(([A-Z_]+)\)/gu)) {
    codes.add(new RegExp('const ' + name + ': &str = "([a-z_]+)"', 'u').exec(excluded)![1]);
  }
  return { codes, unnamed };
}

it('has words for every code with which a review, an approval or a send is refused', () => {
  const { codes, unnamed } = collect();
  // A new place which passes a code on needs its source read above.
  expect(unnamed.sort()).toEqual([
    'delivery.rs (code)', 'employer_exclusions.rs (code)',
    // The release of a portal action, which sends no mail.
    'history.rs passed on',
  ]);
  for (const found of ['stale_packet', 'connection_changed', 'vault_unavailable', 'vacancy_closed', 'employer_unknown',
    'duplicate_application', 'stale_revision', 'personal_letter_not_delivered']) expect(codes).toContain(found);
  const missing = [...codes].filter(code => !Object.hasOwn(deliveryRefusals, code) &&
    !unconfirmed.includes(code) && !otherActions.includes(code));
  expect(missing).toEqual([]);
});

it('says that nothing was sent, except while another send is running', () => {
  for (const [code, sentence] of Object.entries(deliveryRefusals)) {
    if (code === 'operation_in_progress') expect(sentence).not.toMatch(/sent/iu);
    else expect(sentence, code).toMatch(/nothing was sent|sent nothing|so it sent nothing/iu);
  }
  for (const code of unconfirmed) expect(Object.hasOwn(deliveryRefusals, code)).toBe(false);
});

it('says of an imported history only where to look the job up', () => {
  expect(deliveryRefusals.application_history_requires_review)
    .toBe('Nothing was sent. The application history you imported lists this job. Look it up there.');
});
