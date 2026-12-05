export type ReaderRuleProposal = {
  proposalId: string; proposalDigest: string; goalId: string; campaignId: string;
  campaignRevision: number; mandateRevision: number; sourceId: string; sourceRevision: number;
  origin: string; pathPrefix: string; mode: 'detail' | 'list'; observationId: string;
  queryRule?: { path: string; key: string } | null;
  rule: { root: string; title: string; text: string | null; link: string | null };
  items: Array<{ title: string; url: string }>;
};

export type ReaderRuleReviewProjection = { state: 'review_required'; proposal: ReaderRuleProposal } | { state: 'no_review' };
export type ReaderRuleReviewReceipt = {
  state: 'review_required' | 'saved' | 'stale';
  proposalId: string; proposalDigest: string; sourceId: string; revision: number;
};
type Options = {
  view: ReaderRuleReviewProjection;
  confirm: (proposal: ReaderRuleProposal) => Promise<ReaderRuleReviewReceipt>;
  check: (proposal: ReaderRuleProposal) => Promise<ReaderRuleReviewReceipt>;
  onBack: () => void;
};

export function mountReaderRuleReview(host: HTMLElement, options: Options) {
  const doc = host.ownerDocument;
  let live = true;
  let state: 'review' | 'confirming' | 'check' | 'checking' | 'closed' = 'review';

  function el<K extends keyof HTMLElementTagNameMap>(tag: K, value?: string, className?: string) {
    const node = doc.createElement(tag);
    if (value !== undefined) node.textContent = value;
    if (className) node.className = className;
    return node;
  }
  function button(label: string, action: () => void, primary = false) {
    const node = el('button', label, 'button ' + (primary ? 'button-primary' : 'button-secondary'));
    node.type = 'button';
    node.addEventListener('click', action);
    return node;
  }
  function facts(rows: [string, string][]) {
    const list = el('dl', undefined, 'agent-facts');
    for (const [label, value] of rows) list.append(el('dt', label), el('dd', value));
    return list;
  }

  const panel = el('section', undefined, 'detail agent-session');
  const heading = el('h1', 'Review browser reading rule');
  heading.tabIndex = -1;
  const status = el('p', '', 'supporting');
  status.setAttribute('role', 'status');
  const actions = el('div', undefined, 'actions');
  const back = button('Back', () => { if (live) options.onBack(); });
  panel.append(heading, status);
  host.replaceChildren(panel);
  heading.focus();

  if (options.view.state === 'no_review') {
    status.textContent = 'No browser reading rule is waiting for confirmation.';
    actions.append(back);
    panel.append(actions);
    return { dispose() { live = false; panel.remove(); } };
  }

  const proposal = structuredClone(options.view.proposal);
  function accepts(receipt: ReaderRuleReviewReceipt) {
    return receipt.proposalId === proposal.proposalId && receipt.proposalDigest === proposal.proposalDigest
      && receipt.sourceId === proposal.sourceId
      && (receipt.state === 'saved' ? receipt.revision === proposal.sourceRevision + 1
        : receipt.state === 'stale' || (receipt.state === 'review_required' && receipt.revision === proposal.sourceRevision));
  }
  function syncActions() {
    confirm.hidden = state === 'check' || state === 'checking' || state === 'closed';
    confirm.disabled = state !== 'review';
    check.hidden = state !== 'check' && state !== 'checking';
    check.disabled = state !== 'check';
  }
  async function resolve(method: 'confirm' | 'check') {
    if (!live || state !== (method === 'confirm' ? 'review' : 'check')) return;
    const control = method === 'confirm' ? confirm : check;
    const hadFocus = doc.activeElement === control;
    state = method === 'confirm' ? 'confirming' : 'checking';
    status.textContent = method === 'confirm' ? 'Saving the reviewed rule…' : 'Checking the same proposal…';
    syncActions();
    try {
      const receipt = await options[method](structuredClone(proposal));
      if (!live) return;
      if (!accepts(receipt)) throw new Error('Review receipt did not match');
      if (receipt.state === 'saved') {
        state = 'closed';
        status.textContent = 'Reading rule saved. Revision ' + receipt.revision + '.';
      } else if (receipt.state === 'stale') {
        state = 'closed';
        status.textContent = 'This proposal is no longer current.';
      } else if (method === 'check') {
        state = 'review';
        status.textContent = 'This exact proposal is waiting for confirmation.';
      } else {
        throw new Error('Approval not settled');
      }
    } catch {
      if (!live) return;
      state = 'check';
      status.textContent = 'The outcome could not be confirmed. Check this proposal before another action.';
    }
    const restore = hadFocus && (doc.activeElement === control || doc.activeElement === doc.body);
    syncActions();
    if (restore) (state === 'review' ? confirm : state === 'check' ? check : back).focus();
  }

  const confirm = button('Confirm reading rule', () => void resolve('confirm'), true);
  const check = button('Check proposal', () => void resolve('check'));
  const evidence = el('ul');
  for (const item of proposal.items) {
    const entry = el('li');
    entry.append(el('strong', item.title), el('p', item.url, 'agent-verbatim'));
    evidence.append(entry);
  }
  const rule = el('details');
  rule.append(el('summary', 'Exact reading rule'), facts([
    ['Content', proposal.rule.root], ['Title', proposal.rule.title],
    ...(proposal.rule.text ? [['Excerpt', proposal.rule.text] as [string, string]] : []),
    ...(proposal.rule.link ? [['Listing link', proposal.rule.link] as [string, string]] : []),
  ]));
  actions.append(confirm, check, back);
  panel.append(facts([
    ['Source', proposal.origin + proposal.pathPrefix],
    ...(proposal.queryRule ? [['Public posting parameter', proposal.queryRule.path + '?' + proposal.queryRule.key] as [string, string]] : []),
    ['Reads', proposal.mode === 'detail' ? 'Individual posting' : 'Listing results'],
    ['Current source revision', String(proposal.sourceRevision)],
  ]), el('h2', 'Observed public evidence'), evidence, rule, actions);
  syncActions();
  return { dispose() { live = false; panel.remove(); } };
}
