import type {
  Assessment, Comparison, Components, CriterionResult, Direction, HistoryEntry,
  Importance, JudgmentView, OfficialView, Passage,
} from './types';

export const importanceLabel: Record<Importance, string> = {
  1: 'Useful', 2: 'Important', 3: 'Essential to investigate',
};

export const directionLabel: Record<Direction, string> = {
  supports: 'Supports this priority', opposes: 'Works against it',
};

const componentLabel: Record<keyof Components, string> = {
  favorable: 'Favorable', contrary: 'Contrary', conflicting: 'Conflicting', unknown: 'Unknown',
};

const judgmentStatus: Record<JudgmentView['status'], string> = {
  active: 'Active',
  officialUnavailable: 'Official observation no longer current',
  criterionReplaced: 'Criterion replaced',
  corrected: 'Superseded by a correction',
  withdrawn: 'Withdrawn',
};

const eventLabel: Record<HistoryEntry['kind'], string> = {
  criteria: 'Priorities revised', add: 'Statement recorded', correct: 'Statement corrected', withdraw: 'Statement withdrawn',
};

export function el<K extends keyof HTMLElementTagNameMap>(doc: Document, tag: K, text?: string) {
  const node = doc.createElement(tag);
  if (text !== undefined) node.textContent = text;
  return node;
}

export function button(doc: Document, text: string, action: () => void, primary = false) {
  const control = el(doc, 'button', text);
  control.type = 'button';
  control.className = 'button ' + (primary ? 'button-primary' : 'button-secondary');
  control.addEventListener('click', () => {
    if (control.isConnected && !control.disabled && control.getAttribute('aria-disabled') !== 'true') action();
  });
  return control;
}

let fieldLabelSequence = 0;

export function label<T extends HTMLElement>(doc: Document, text: string, control: T) {
  const wrapper = el(doc, 'div');
  wrapper.className = 'company-priority-field';
  const caption = el(doc, 'label', text);
  control.id = `company-priority-field-${++fieldLabelSequence}`;
  caption.htmlFor = control.id;
  wrapper.append(caption, control);
  return wrapper;
}

export function option(doc: Document, text: string, value: string) {
  const control = el(doc, 'option', text);
  control.value = value;
  return control;
}

let choiceListSequence = 0;

export function choiceList(doc: Document, name: string, showSelection = false) {
  const element = el(doc, 'div');
  element.className = 'company-priority-choice';
  const select = el(doc, 'select');
  select.id = 'company-priority-choice-' + ++choiceListSequence;
  const heading = el(doc, 'label', name);
  heading.htmlFor = select.id;
  element.append(heading, select);

  const caption = showSelection ? el(doc, 'p') : null;
  if (caption) {
    caption.id = select.id + '-selection';
    caption.className = 'company-priority-choice-selection';
    select.setAttribute('aria-describedby', caption.id);
    element.append(caption);
  }

  function showSelected() {
    if (caption) caption.textContent = select.selectedOptions[0]?.label ?? '';
  }
  select.addEventListener('input', showSelected);
  select.addEventListener('change', showSelected);
  return {
    element, select,
    setOptions(options: HTMLOptionElement[], selected: string) {
      // Setting size can change the browser's default selection. Set the
      // exact intended value after both the options and row count are set.
      select.replaceChildren(...options);
      select.size = Math.max(2, Math.min(4, options.length));
      select.value = selected;
      showSelected();
    },
  };
}

export const scoped = (team: string | null) => team === null ? 'General' : `${team} (team)`;

export function includesScope(scope: string, team: string | null) {
  return scope === 'all' || (team === null ? scope === 'general' : scope === 'team:' + team);
}
export const attention = (value: number | null) =>
  value === null ? 'Unassessed' : `Attention balance ${value > 0 ? '+' : ''}${value}`;

const date = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC' });

export function timestamp(seconds: number) {
  return date.format(seconds * 1000) + ' UTC';
}

function pair(doc: Document, facts: HTMLElement, term: string, value: string) {
  facts.append(el(doc, 'dt', term), el(doc, 'dd', value));
}

export function describePassage(doc: Document, passage: Passage, official: boolean) {
  const article = el(doc, 'div');
  article.className = 'company-priority-passage';
  const facts = el(doc, 'dl');
  pair(doc, facts, 'Attribution', official ? 'Saved official observation' : 'Quotation recorded by you');
  pair(doc, facts, 'Source description', passage.description);
  pair(doc, facts, 'Source type', passage.sourceType);
  pair(doc, facts, 'Citation', passage.url);
  pair(doc, facts, 'Consulted on', passage.accessed);
  pair(doc, facts, 'Published on', passage.published ?? 'Publication date unavailable');
  pair(doc, facts, 'Scope', scoped(passage.team));
  article.append(el(doc, 'blockquote', passage.quote), facts);
  return article;
}

export function describeOfficial(doc: Document, official: OfficialView) {
  const detail = el(doc, 'details');
  const status: Record<OfficialView['outcome'], string> = {
    confirmed: 'Confirmed', unchanged: 'Confirmed unchanged', changed: 'Official source changed',
    unavailable: 'Official source unavailable', wrongPublisher: 'Publisher could not be confirmed',
  };
  detail.append(el(doc, 'summary', 'Saved official observation'),
    el(doc, 'p', status[official.outcome] + ' · ' + timestamp(official.observedAt)),
    describePassage(doc, official.passage, true));
  return detail;
}

export function describeJudgment(doc: Document, judgment: JudgmentView) {
  const article = el(doc, 'article');
  article.className = 'company-priority-statement';
  article.append(el(doc, 'p', directionLabel[judgment.direction] + ' · ' + judgmentStatus[judgment.status]),
    el(doc, 'p', 'Recorded ' + timestamp(judgment.at)));
  if (judgment.statusAt !== null) article.append(el(doc, 'p', 'Status changed ' + timestamp(judgment.statusAt)));
  article.append(describePassage(doc, judgment.passage, judgment.official));
  return article;
}

function totals(doc: Document, components: Components, balance: number | null) {
  const group = el(doc, 'div');
  const list = el(doc, 'dl');
  list.className = 'company-priority-totals';
  for (const key of Object.keys(componentLabel) as (keyof Components)[]) {
    pair(doc, list, componentLabel[key], String(components[key]));
  }
  group.append(el(doc, 'p', attention(balance)), list,
    el(doc, 'p', 'Attention is favorable weight minus contrary weight. Conflicting and unknown weights count on neither side.'));
  if (components.conflicting > 0) group.append(el(doc, 'p', 'Compare the conflicting accounts below.'));
  return group;
}

function localTotals(criteria: CriterionResult[]) {
  const components: Components = { favorable: 0, contrary: 0, conflicting: 0, unknown: 0 };
  for (const result of criteria) components[result.outcome] += result.criterion.importance;
  const balance = criteria.some(result => result.outcome !== 'unknown') ? components.favorable - components.contrary : null;
  return { components, balance };
}

export function describeAssessment(doc: Document, assessment: Assessment, options: {
  scope?: string;
  criterionHeading?: 'h4' | 'h6';
  actions?: (judgment: JudgmentView, result: CriterionResult, index: number) => HTMLElement;
} = {}) {
  const scope = options.scope ?? 'all';
  const section = el(doc, 'div');
  section.className = 'company-priority-assessment';
  section.append(el(doc, 'p', assessment.criteriaRevision === 0 ? 'No priorities saved for this goal.'
    : `Priority revision ${assessment.criteriaRevision} · Evidence revision ${assessment.evidenceRevision}`));

  if (assessment.criteriaEffectiveAt !== null) {
    section.append(el(doc, 'p', 'Priorities effective ' + timestamp(assessment.criteriaEffectiveAt)));
  }

  const main = assessment.criteria.filter(({ criterion }) => includesScope(scope, criterion.team));
  const overall = scope === 'all' ? { components: assessment.components, balance: assessment.attention } : localTotals(main);
  section.append(totals(doc, overall.components, overall.balance));
  appendCriteria(section, main, options.actions, options.criterionHeading);
  if (main.length === 0 && scope !== 'all') section.append(el(doc, 'p', 'No priorities recorded for this scope.'));
  if (scope.startsWith('team:')) {
    const general = assessment.criteria.filter(result => result.criterion.team === null);
    const context = el(doc, 'section');
    context.append(el(doc, 'h4', 'General context'));
    if (general.length) appendCriteria(context, general, options.actions);
    else context.append(el(doc, 'p', 'No General priorities recorded.'));
    section.append(context);
  }
  return section;
}

function appendCriteria(parent: HTMLElement, criteria: CriterionResult[],
  actions?: (judgment: JudgmentView, result: CriterionResult, index: number) => HTMLElement,
  criterionHeading: 'h4' | 'h6' = 'h4') {
  const doc = parent.ownerDocument;
  const list = el(doc, 'ol');
  for (const result of criteria) {
    const { criterion, judgments, outcome } = result;
    const item = el(doc, 'li');
    item.append(el(doc, criterionHeading, criterion.text),
      el(doc, 'p', [scoped(criterion.team), importanceLabel[criterion.importance], componentLabel[outcome]].join(' · ')));
    if (outcome === 'unknown') item.append(el(doc, 'p', `Question: What do we know about ${criterion.text}?`));
    judgments.forEach((judgment, index) => {
      const account = describeJudgment(doc, judgment);
      if (judgment.status === 'active' && actions) account.append(actions(judgment, result, index));
      item.append(account);
    });
    list.append(item);
  }
  if (criteria.length) parent.append(list);
}

export function describeComparison(doc: Document, comparisons: Comparison[]) {
  const block = el(doc, 'div');
  const assessed = comparisons.filter(row => row.attention !== null)
    .sort((left, right) => (right.attention ?? 0) - (left.attention ?? 0));
  const unknown = comparisons.filter(row => row.attention === null);
  block.append(el(doc, 'p', `${comparisons.length} followed ${comparisons.length === 1 ? 'company' : 'companies'} · ${assessed.length} of ${comparisons.length} assessed`),
    el(doc, 'p', 'Assessed companies appear by highest attention balance first. Ties keep their saved order.'));
  if (assessed.length) block.append(el(doc, 'h4', 'Assessed companies'), rows(assessed, 'ol'));
  if (unknown.length) block.append(el(doc, 'h4', 'Unassessed companies'), rows(unknown, 'ul'));
  return block;

  function rows(companies: Comparison[], tag: 'ol' | 'ul') {
    const list = el(doc, tag);
    for (const entry of companies) {
      const row = el(doc, 'li');
      row.append(el(doc, 'strong', entry.label), el(doc, 'p', entry.authorityUrl),
        el(doc, 'p', attention(entry.attention)));
      list.append(row);
    }
    return list;
  }
}

export function describeHistory(doc: Document, entries: HistoryEntry[]) {
  const list = el(doc, 'ol');
  for (const entry of entries) {
    const item = el(doc, 'li');
    const result = el(doc, 'details');
    result.append(el(doc, 'summary', `${eventLabel[entry.kind]} · ${timestamp(entry.at)}`),
      describeAssessment(doc, entry.assessment));
    const shown = entry.assessment.criteria.flatMap(criterion => criterion.judgments);
    const changes = entry.evidence.filter(statement => !shown.some(existing => existing.id === statement.id
      && existing.status === statement.status && existing.statusAt === statement.statusAt));
    if (changes.length) {
      result.append(el(doc, 'h4', 'Statements in this decision'));
      for (const statement of changes) result.append(describeJudgment(doc, statement));
    }
    item.append(result);
    list.append(item);
  }
  return list;
}
