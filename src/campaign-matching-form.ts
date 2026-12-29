import { newCriterion, type CriterionDraft, type MatchingDraft, type MatchingPlan } from './campaign-matching';
import type { Fact } from './local-profile-facts';

export function matchingForm(doc: Document, draft: MatchingDraft, facts: Fact[] | null, update: (focus?: string) => void, loadFacts: () => void,
  localOnly = false) {
  const box = doc.createElement('fieldset');
  const legend = doc.createElement('legend'); legend.textContent = localOnly ? 'Matching criteria for this goal' : 'Vacancy matching'; box.append(legend);
  function label(parent: HTMLElement, name: string, input: HTMLElement) {
    const row = doc.createElement('label');
    const caption = doc.createElement('span'); caption.textContent = name;
    row.className = 'field';
    if (localOnly && input instanceof HTMLInputElement && input.type === 'checkbox') {
      row.classList.add('personal-assessment-fact'); row.append(input, caption);
    } else row.append(caption, input);
    parent.append(row);
  }
  function select(parent: HTMLElement, name: string, value: string, items: [string, string][], change: (value: string) => void, id?: string) {
    const control = doc.createElement('select');
    if (id) control.id = id;
    for (const [key, title] of items) { const opt = doc.createElement('option'); opt.value = key; opt.textContent = title; control.append(opt); }
    control.value = value; control.addEventListener('change', () => change(control.value)); label(parent, name, control);
  }
  function input(parent: HTMLElement, name: string, value: string, change: (value: string) => void, required = true, id?: string) {
    const control = doc.createElement('input'); control.type = 'text'; control.value = value; control.required = required;
    if (id) control.id = id;
    control.addEventListener('input', () => change(control.value)); label(parent, name, control);
  }
  function button(parent: HTMLElement, name: string, run: () => void) {
    const control = doc.createElement('button'); control.type = 'button'; control.textContent = name; control.className = 'button button-secondary';
    control.addEventListener('click', run); parent.append(control); return control;
  }
  if (!localOnly) {
    const enable = doc.createElement('input'); enable.type = 'checkbox'; enable.checked = draft.enabled; enable.id = 'enable-vacancy-matching';
    enable.addEventListener('change', () => { draft.enabled = enable.checked; update(enable.id); if (draft.enabled) loadFacts(); });
    label(box, 'Assess vacancies against my criteria', enable);
  }
  if (!draft.enabled) return box;
  draft.criteria.forEach((c, i) => {
    const group = doc.createElement('fieldset'); const title = doc.createElement('legend');
    title.textContent = 'Criterion ' + (i + 1); group.append(title); box.append(group);
    const nameId = 'matching-label-' + i, typeId = 'matching-type-' + i, formatId = 'matching-format-' + i;
    const requiresName = c.kind === 'employer' && c.format === 'number';
    input(group, requiresName ? 'Criterion name' : 'Criterion name (optional)', c.label, v => c.label = v, requiresName, nameId);
    select(group, 'Importance', c.mode, [['required', 'Required'], ['preferred', 'Preferred']], v => c.mode = v as CriterionDraft['mode']);
    select(group, 'Compare', c.kind, [['condition','Working condition'], ['hours','Weekly hours'], ['skill','Skill or experience'],
      ['title', 'Job title'], ['organization', 'Employer name'], ['location', 'Location'],
      ['offer', 'Custom posting phrase (advanced)'], ['employer', 'Custom employer and contribution phrases (advanced)']], v => {
        c.kind = v as CriterionDraft['kind']; update(typeId);
      }, typeId);
    const compareText = c.kind === 'offer' || c.kind === 'employer';
    if (compareText) {
      input(group, 'Words before the value in the posting', c.postingPrefix, v => c.postingPrefix = v);
      if (c.kind === 'employer') input(group, 'Words before the value in a confirmed contribution', c.factPrefix, v => c.factPrefix = v);
      select(group, 'Value format', c.format, [['text', 'Exact text'], ['number', 'Number with a unit']], v => {
        c.format = v as CriterionDraft['format']; update(formatId);
      }, formatId);
    }
    if (compareText && c.format === 'number') {
      input(group, 'Unit in the source', c.unit, v => c.unit = v);
      input(group, 'Range separator (optional, include spaces)', c.rangeSeparator, v => c.rangeSeparator = v, false);
      if (c.kind === 'offer') input(group, 'Accepted amount or range with unit', c.accepted, v => c.accepted = v);
    } else {
      const name = c.kind === 'hours' ? 'Weekly hours or range (for example 18–24)' : c.kind === 'skill' ? 'Skill to compare with your contributions'
        : c.kind === 'condition' ? 'Describe the working condition you want' : c.kind === 'employer' ? 'Recognized values (comma separated)' : 'Accepted values (comma separated)';
      input(group, name, c.accepted, v => c.accepted = v);
    }
    if (draft.criteria.length > 1) button(group, 'Remove criterion ' + (i + 1), () => {
      draft.criteria.splice(i, 1); update('matching-label-' + Math.min(i, draft.criteria.length - 1));
    });
  });
  if (draft.criteria.length < 24) button(box, 'Add criterion', () => {
    draft.criteria.push(newCriterion()); update('matching-label-' + (draft.criteria.length - 1));
  });
  select(box, 'When required evidence is unknown', draft.unknownEvidence, [['ask', 'Keep for review'], ['skip', 'Skip the vacancy']],
    v => draft.unknownEvidence = v as MatchingDraft['unknownEvidence']);
  if (!localOnly) select(box, 'Interpret unclear posting language', draft.interpretation, [['off', 'Use local evidence only'],
    ['review', 'Ask the selected model for a proposal to review'], ['delegate', 'Allow corroborated model interpretations']],
    v => { draft.interpretation = v as MatchingDraft['interpretation']; update('interpretation-policy'); }, 'interpretation-policy');
  if (!localOnly && draft.interpretation !== 'off') {
    const info = doc.createElement('p'); info.textContent = 'The selected model receives verified posting text, the criteria in scope and the confirmed contributions you choose below.';
    box.append(info);
    input(box, 'Maximum model interpretations per campaign revision', draft.maxInterpretations, v => draft.maxInterpretations = v);
  }
  const advanced = doc.createElement('details'), advancedLabel = doc.createElement('summary'); advancedLabel.textContent = 'Advanced requirement coverage';
  advanced.append(advancedLabel); box.append(advanced);
  input(advanced, 'Requirement headings (optional, comma separated)', draft.headings, v => draft.headings = v, false);
  input(advanced, 'Words indicating a requirement (comma separated)', draft.markers, v => draft.markers = v);
  const contributions = doc.createElement('fieldset'); const factTitle = doc.createElement('legend');
  contributions.dataset.matchingFacts = '';
  factTitle.textContent = 'Confirmed contributions to use'; contributions.append(factTitle); box.append(contributions);
  if (!facts?.length) {
    const info = doc.createElement('p'); info.textContent = facts ? 'No confirmed contributions are available. Requirements can remain unknown.' : 'Confirmed contributions have not been loaded.';
    contributions.append(info);
    if (!facts && !localOnly) button(contributions, 'Load confirmed contributions', loadFacts);
  }
  if (localOnly) button(contributions, facts ? 'Refresh Career profile' : 'Use Career profile', loadFacts).dataset.personalFactsLoad = '';
  for (const f of facts ?? []) {
    const control = doc.createElement('input'); control.type = 'checkbox';
    if (localOnly) { control.dataset.factId = f.id; control.dataset.factRevision = f.revision; }
    control.checked = draft.selectedFacts.some(ref => ref.id === f.id && ref.revision === f.revision);
    control.addEventListener('change', () => {
      draft.selectedFacts = draft.selectedFacts.filter(ref => ref.id !== f.id);
      if (control.checked) draft.selectedFacts.push({ id: f.id, revision: f.revision });
    });
    label(contributions, f.contribution + ' — ' + f.source + (localOnly ? ' · Confirmed ' + f.confirmedAt + ' · Revision ' + f.revision : ''), control);
  }
  return box;
}

export function matchingCriterionName(plan: MatchingPlan, criterion: MatchingPlan['criteria'][number]) {
  return plan.criteria.filter(item => item.label === criterion.label).length > 1
    ? 'Criterion ' + (plan.criteria.indexOf(criterion) + 1) + ' · ' + criterion.label : criterion.label;
}

export function matchingSummary(doc: Document, plan: MatchingPlan, facts: Fact[] | null, model?: string, showConfirmation = false) {
  const group = doc.createElement('section');
  const title = doc.createElement('h3'); title.textContent = 'Matching criteria'; group.append(title);
  const list = doc.createElement('ul');
  const describePhrase = (phrase: { kind: 'capture'; prefix: string; suffix: string } | { kind: 'exact'; text: string; value: string | null }) =>
    phrase.kind === 'capture' ? '“' + phrase.prefix + '[value]' + phrase.suffix + '”' : '“' + phrase.text + '”' + (phrase.value ? ' → ' + phrase.value : '');
  for (const c of plan.criteria) {
    const item = doc.createElement('li');
    const r = c.rule;
    item.textContent = [matchingCriterionName(plan, c), c.mode, r.kind === 'employer' ? 'Employer requirement' : r.accepted].join(' · ');
    const lines: string[] = [];
    if (r.kind === 'metadata') lines.push('Posting field: ' + r.field);
    else if (r.kind === 'offer') lines.push('Posting text: ' + r.phrases.map(describePhrase).join(' / '));
    else lines.push(...r.clauses.map(clause => 'Posting (' + clause.force + '): ' + describePhrase(clause.phrase)),
      'Confirmed contribution: ' + r.factPhrases.map(describePhrase).join(' / '),
      r.factExhaustive ? 'Selected facts are exhaustive.' : 'Missing fact evidence remains unknown.');
    lines.push(r.values.kind === 'number' ? 'Unit: ' + r.values.unit + (r.values.rangeSeparator ? ' · Range separator: “' + r.values.rangeSeparator + '”' : '')
      : 'Recognized text: ' + r.values.terms.join(', '));
    const details = doc.createElement('details'), summary = doc.createElement('summary'); summary.textContent = 'Comparison details';
    details.dataset.comparison = c.key;
    details.append(summary);
    for (const line of lines) { const p = doc.createElement('p'); p.textContent = line; details.append(p); }
    item.append(details);
    list.append(item);
  }
  group.append(list);
  const policy = doc.createElement('p'); policy.textContent = 'Unknown required evidence: ' + (plan.unknownEvidence === 'ask' ? 'keep for review' : 'skip') + '.';
  group.append(policy);
  const coverage = doc.createElement('p'); coverage.textContent = 'Requirements: ' + (plan.coverage.headings.join(', ') || 'whole posting')
    + '. Obligation markers: ' + plan.coverage.obligationMarkers.join(', ') + '.'; group.append(coverage);
  const refs = doc.createElement('ul'), label = doc.createElement('p');
  label.textContent = plan.selectedFacts.length ? 'Selected confirmed contributions' : 'No confirmed contributions selected.';
  group.append(label);
  for (const ref of plan.selectedFacts) {
    const item = doc.createElement('li'), f = facts?.find(f => f.id === ref.id && f.revision === ref.revision);
    item.textContent = (f ? f.contribution + ' — ' + f.source + (showConfirmation ? ' · Confirmed ' + f.confirmedAt : '') : ref.id) + ' · Revision ' + ref.revision; refs.append(item);
  }
  if (plan.selectedFacts.length) group.append(refs);
  if (plan.semantic) {
    const policy = plan.semantic, title = doc.createElement('h4'); title.textContent = 'Model interpretation'; group.append(title);
    for (const line of [model ?? 'Saved model connection', 'Connection generation: ' + policy.connectionGeneration,
      'Maximum interpretations: ' + policy.maxInterpretations,
      policy.permission === 'delegate' ? 'Corroborated interpretations may contribute to eligibility.' : 'Model proposals require review.',
      'The selected model receives verified posting text, the selected contributions and these criteria: ' +
      plan.criteria.filter(c => policy.criteria.includes(c.key)).map(c => c.label).join(', ')]) {
      const p = doc.createElement('p'); p.textContent = line; group.append(p);
    }
  }
  return group;
}
