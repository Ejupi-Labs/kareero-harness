import { focusWorkspaceControl } from '../workspace-focus';
import { button, choiceList, describeJudgment, describePassage, directionLabel, el, importanceLabel, includesScope, label, option, scoped } from './presentation';
import type {
  Criterion, CriterionDraft, Direction, Importance, JudgmentView, OfficialView, PriorityChange, PrioritySource, PriorityView,
} from './types';

let sourceTypeHintSequence = 0;
let editorHeadingSequence = 0;

export type EditorIntent =
  | { kind: 'criteria'; criteria: Criterion[] }
  | { kind: 'add'; criteria: Criterion[]; scope: string }
  | { kind: 'correct' | 'withdraw'; judgment: JudgmentView; criterion: Criterion };

export interface PriorityEditor {
  element: HTMLFormElement;
  heading: HTMLHeadingElement;
  submit: HTMLButtonElement;
  onChange(handler: () => void): void;
  reconcile(view: PriorityView): boolean;
}

function field(doc: Document, type: string, value: string, maxLength?: number) {
  const node = el(doc, 'input');
  node.type = type;
  node.value = value;
  if (maxLength !== undefined) node.maxLength = maxLength;
  return node;
}

function scalarLimit(value: string, limit: number) {
  return [...value].length <= limit;
}

function selectedImportance(value: string): Importance {
  return value === '3' ? 3 : value === '2' ? 2 : 1;
}

export function createEditor(doc: Document, intent: EditorIntent, official: OfficialView | null, hooks: {
  review(change: PriorityChange, submit: HTMLButtonElement): void;
  cancel(): void;
  invalid(message: string): void;
}): PriorityEditor {
  const form = el(doc, 'form');
  form.className = 'company-priority-editor';
  form.noValidate = true;
  let changed = () => {};
  const name = {
    criteria: 'Set priorities', add: 'Record evidence', correct: 'Correct statement', withdraw: 'Withdraw statement',
  }[intent.kind];
  const heading = el(doc, 'h4', name);
  heading.id = `company-priority-editor-heading-${++editorHeadingSequence}`;
  form.setAttribute('aria-labelledby', heading.id);
  heading.tabIndex = -1;
  form.append(heading);
  const fields = intent.kind === 'criteria'
    ? criteriaFields(form, intent.criteria, () => changed())
    : statementFields(form, intent, official);
  const submit = button(doc, 'Review changes', () => {}, true);
  submit.type = 'submit';
  const actions = el(doc, 'div');
  actions.className = 'actions company-priority-actions';
  actions.append(submit, button(doc, 'Cancel editing', hooks.cancel));
  form.append(actions);
  form.addEventListener('input', () => changed());
  form.addEventListener('change', () => changed());
  form.addEventListener('submit', event => {
    event.preventDefault();
    if (submit.disabled || submit.getAttribute('aria-disabled') === 'true') return;
    const value = fields.read();
    if (typeof value === 'string') hooks.invalid(value);
    else hooks.review(value, submit);
  });
  return { element: form, heading, submit, reconcile: fields.reconcile, onChange(handler) { changed = handler; } };
}

function criteriaFields(form: HTMLFormElement, current: Criterion[], changed: () => void) {
  const doc = form.ownerDocument;
  const list = el(doc, 'div');
  const blank = (): CriterionDraft => ({ text: '', team: null, importance: 1 });
  let baseline = current;
  let rows: CriterionDraft[] = current.length ? current.map(item => ({ ...item })) : [blank()];
  let read = () => rows;
  const add = button(doc, 'Add priority', () => {
    rows = read();
    if (rows.length >= 12) return;
    rows.push(blank());
    draw(rows.length - 1);
    changed();
  });
  form.append(el(doc, 'p', 'Priorities apply to all followed companies in this goal.'),
    el(doc, 'p', 'Importance sets the weight of an answer: 1 Useful, 2 Important, 3 Essential to investigate.'),
    el(doc, 'p', 'Changing wording or scope asks a new question. Changing only importance keeps applicable evidence.'),
    list, add);

  function draw(focusIndex?: number) {
    list.replaceChildren();
    const inputs = rows.map((row, index) => {
      const number = index + 1;
      const group = el(doc, 'fieldset');
      group.append(el(doc, 'legend', `Priority ${number}`));
      const text = field(doc, 'text', row.text);
      const scopeChoice = choiceList(doc, `Scope ${number}`);
      const scope = scopeChoice.select;
      scopeChoice.setOptions([option(doc, 'General', 'general'), option(doc, 'Named team', 'team')],
        row.team === null ? 'general' : 'team');
      const team = field(doc, 'text', row.team ?? '');
      const teamField = label(doc, `Team name ${number}`, team);
      const weightChoice = choiceList(doc, `Importance ${number}`);
      const weight = weightChoice.select;
      weightChoice.setOptions(([1, 2, 3] as const).map(n =>
        option(doc, `${n} · ${importanceLabel[n]}`, String(n))), String(row.importance));
      const sync = () => { teamField.hidden = scope.value === 'general'; };
      scope.addEventListener('change', sync);
      sync();
      const choices = el(doc, 'div');
      choices.className = 'company-priority-criteria-choices';
      choices.append(scopeChoice.element, teamField, weightChoice.element);
      group.append(label(doc, `Priority ${number} wording`, text), choices);
      const actions = el(doc, 'div');
      actions.className = 'actions company-priority-actions';
      function move(offset: number) {
        rows = read();
        const target = index + offset;
        [rows[index], rows[target]] = [rows[target]!, rows[index]!];
        draw(target);
        changed();
      }
      const up = button(doc, `Move priority ${number} earlier`, () => move(-1));
      up.disabled = index === 0;
      const down = button(doc, `Move priority ${number} later`, () => move(1));
      down.disabled = index === rows.length - 1;
      actions.append(up, down, button(doc, `Remove priority ${number}`, () => {
        rows = read();
        rows.splice(index, 1);
        draw(Math.min(index, rows.length - 1));
        changed();
      }));
      group.append(actions);
      list.append(group);
      return { text, scope, team, weight, id: row.id };
    });
    read = () => inputs.map(({ text, scope, team, weight, id }) => ({
      ...(id === undefined ? {} : { id }),
      text: text.value,
      team: scope.value === 'team' ? team.value : null,
      importance: selectedImportance(weight.value),
    }));
    add.disabled = rows.length >= 12;
    if (focusIndex !== undefined) focusWorkspaceControl(inputs[focusIndex]?.text ?? add);
  }

  draw();
  return {
    reconcile(view: PriorityView) {
      baseline = view.assessment.criteria.map(item => item.criterion);
      return true;
    },
    read(): PriorityChange | string {
      const criteria = read().map(({ id, ...row }) =>
        id !== undefined && baseline.some(original => original.id === id) ? { ...row, id } : row);
      if (criteria.length === 0 && baseline.length === 0) return 'Add at least one priority before the first save.';
      if (criteria.some(row => !row.text.trim() || !scalarLimit(row.text, 160)
        || (row.team !== null && (!row.team.trim() || !scalarLimit(row.team, 80))))) {
        return 'Enter a priority of up to 160 characters and a name for each team scope.';
      }
      return { kind: 'criteria', criteria };
    },
  };
}

function statementFields(form: HTMLFormElement, intent: Exclude<EditorIntent, { kind: 'criteria' }>, official: OfficialView | null) {
  const doc = form.ownerDocument;
  if (intent.kind === 'withdraw') {
    form.append(el(doc, 'p', `Withdraw the statement for ${intent.criterion.text} · ${scoped(intent.criterion.team)}.`),
      el(doc, 'p', 'The original statement remains in history.'), describeJudgment(doc, intent.judgment));
    return {
      reconcile: (view: PriorityView) => originalStatement(view, intent.criterion, intent.judgment),
      read: (): PriorityChange => ({ kind: 'withdraw', judgment: intent.judgment.id }),
    };
  }

  const original = intent.kind === 'correct' ? intent.judgment : null;
  const initial = original?.official ? null : original?.passage;
  let criteria = intent.kind === 'add' ? intent.criteria : [intent.criterion];
  const criterionChoice = choiceList(doc, 'Criterion', true);
  const criterion = criterionChoice.select;
  function criterionOptions(selected: string) {
    const options = [option(doc, 'Choose criterion', ''),
      ...criteria.map(item => option(doc, `${item.text} · ${scoped(item.team)}`, item.id))];
    criterionChoice.setOptions(options, criteria.some(item => item.id === selected) ? selected : '');
  }
  criterionOptions(original?.criterion ?? '');
  criterion.disabled = original !== null;
  const directionChoice = choiceList(doc, 'Direction');
  const direction = directionChoice.select;
  directionChoice.setOptions([
    option(doc, 'Choose direction', ''),
    option(doc, directionLabel.supports, 'supports'),
    option(doc, directionLabel.opposes, 'opposes'),
  ], original?.direction ?? '');
  const sourceChoice = choiceList(doc, 'Evidence source');
  const source = sourceChoice.select;
  const attribution = el(doc, 'fieldset');
  attribution.append(el(doc, 'legend', 'Personal attribution'));
  const description = field(doc, 'text', initial?.description ?? '');
  const sourceType = field(doc, 'text', initial?.sourceType ?? '');
  const sourceTypeHint = el(doc, 'p', 'Use up to 80 characters.');
  sourceTypeHint.id = `company-priority-source-type-hint-${++sourceTypeHintSequence}`;
  sourceType.setAttribute('aria-describedby', sourceTypeHint.id);
  const url = field(doc, 'url', initial?.url ?? '');
  const quote = el(doc, 'textarea');
  quote.value = initial?.quote ?? '';
  quote.rows = 4;
  const accessed = field(doc, 'date', initial?.accessed ?? '');
  const published = field(doc, 'date', initial?.published ?? '');
  const team = field(doc, 'text', initial?.team ?? '');
  const teamLabel = label(doc, 'Attributed team', team);
  const eligibility = el(doc, 'p');
  attribution.append(el(doc, 'p', 'Enter a public HTTPS citation without private parameters. Kareero will keep the words as entered.'),
    label(doc, 'Source description', description), label(doc, 'Source type', sourceType), sourceTypeHint,
    label(doc, 'Public HTTPS citation', url), label(doc, 'Quotation', quote),
    label(doc, 'Consulted on', accessed), label(doc, 'Published on (optional)', published), teamLabel);
  const observed = el(doc, 'div');

  form.append(criterionChoice.element, directionChoice.element, eligibility,
    sourceChoice.element, attribution, observed);

  const selected = () => criteria.find(item => item.id === criterion.value);
  const canUseOfficial = () => selected()?.team === null
    && official?.passage.team === null && (official.outcome === 'confirmed' || official.outcome === 'unchanged');

  function sourceFields() {
    attribution.hidden = source.value !== 'personal';
    observed.hidden = source.value !== 'official';
    const target = selected()?.team ?? null;
    teamLabel.hidden = target === null;
    eligibility.textContent = target !== null
      ? `This criterion needs an account explicitly attributed to ${target}. The official excerpt is General.`
      : canUseOfficial() ? 'You can use the current saved official observation or record a personal quotation.'
      : 'The saved official observation is unavailable for this review.';
  }

  function sourceChoices(preferred: string) {
    const options = [option(doc, 'Choose evidence source', ''), option(doc, 'Personal quotation', 'personal')];
    const officialAvailable = canUseOfficial();
    if (officialAvailable) options.push(option(doc, 'Saved official observation', 'official'));
    sourceChoice.setOptions(options, preferred === 'official' && !officialAvailable ? '' : preferred);
    observed.replaceChildren();
    if (official) observed.append(describePassage(doc, official.passage, true));
    sourceFields();
  }

  sourceChoices(original?.official ? 'official' : 'personal');
  criterion.addEventListener('change', () => {
    team.value = '';
    sourceChoices(source.value === 'official' ? '' : 'personal');
  });
  source.addEventListener('change', sourceFields);

  function read(): PriorityChange | string {
    const item = selected();
    if (!item) return 'Choose a saved criterion.';
    if (direction.value !== 'supports' && direction.value !== 'opposes') return 'Choose the direction of the evidence.';
    const choice: Direction = direction.value;
    let evidence: PrioritySource;
    if (source.value === 'official' && canUseOfficial()) evidence = { kind: 'official' };
    else {
      if (source.value !== 'personal') return 'Choose the evidence source again before reviewing.';
      const passage = {
        description: description.value, sourceType: sourceType.value, url: url.value,
        quote: quote.value, accessed: accessed.value, published: published.value || null,
        team: item.team === null ? null : team.value,
      };
      if (item.team !== passage.team) return `Attribute the quotation to the exact team, ${item.team}.`;
      if (!scalarLimit(passage.sourceType, 80)) return 'Shorten the source type to 80 characters or fewer.';
      if (!passage.description.trim() || !passage.sourceType.trim() || !passage.quote.trim() || !passage.accessed
        || !scalarLimit(passage.description, 160)
        || !scalarLimit(passage.quote, 2000) || !scalarLimit(passage.url, 2048)) {
        return 'Complete the attribution, consultation date and literal quotation within their limits.';
      }
      let citation: URL | undefined;
      try { citation = new URL(passage.url); }
      catch { /* The same closed validation message covers malformed and unsupported citations. */ }
      if (!citation || citation.protocol !== 'https:' || citation.username || citation.password
        || passage.url.includes('?') || passage.url.includes('#')
        || (passage.published !== null && passage.published > passage.accessed)) {
        return 'Use a public HTTPS citation without parameters and a publication date on or before consultation.';
      }
      evidence = { kind: 'personal', ...passage };
    }
    return original
      ? { kind: 'correct', judgment: original.id, direction: choice, source: evidence }
      : { kind: 'add', criterion: item.id, direction: choice, source: evidence };
  }
  return {
    read,
    reconcile(view: PriorityView) {
      if (intent.kind === 'correct' && !originalStatement(view, intent.criterion, intent.judgment)) return false;
      const previous = selected();
      const differentSource = !sameOfficial(official, view.official);
      official = view.official;
      if (intent.kind === 'add') {
        criteria = view.assessment.criteria.map(item => item.criterion)
          .filter(item => includesScope(intent.scope, item.team));
      }
      const retained = previous && criteria.find(item =>
        item.id === previous.id && item.text === previous.text && item.team === previous.team);
      criterionOptions(retained?.id ?? '');
      sourceChoices(differentSource && source.value === 'official' ? '' : source.value);
      return true;
    },
  };
}

function originalStatement(view: PriorityView, criterion: Criterion, judgment: JudgmentView) {
  return view.assessment.criteria.some(item => item.criterion.id === criterion.id
    && item.criterion.text === criterion.text && item.criterion.team === criterion.team
    && item.judgments.some(statement => statement.id === judgment.id && statement.status === 'active'));
}

export function sameOfficial(original: OfficialView | null, current: OfficialView | null) {
  if (!original || !current) return original === current;
  return original.observedAt === current.observedAt && original.outcome === current.outcome
    && Object.keys(original.passage).every(key => {
      const field = key as keyof OfficialView['passage'];
      return original.passage[field] === current.passage[field];
    });
}
