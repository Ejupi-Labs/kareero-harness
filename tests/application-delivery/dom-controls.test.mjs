import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import test from 'node:test';
import { JSDOM } from 'jsdom';

// Node 24 strips erasable TypeScript. Resolve the product's ordinary Vite-style imports.
registerHooks({ resolve(specifier, context, next) {
  if (specifier.endsWith('.css')) return { url: 'data:text/javascript,export default null', shortCircuit: true };
  if (specifier.startsWith('.') && context.parentURL?.endsWith('.ts') && !/\.[a-z]+$/u.test(specifier)) {
    return next(specifier + '.ts', context);
  }
  return next(specifier, context);
} });
const source = readFileSync(new URL('./dom-controls.js', import.meta.url), 'utf8');
const id = n => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
const settle = () => new Promise(resolve => setImmediate(resolve));
function fixture(markup = '<main></main>') {
  const { window } = new JSDOM(markup, { runScripts: 'outside-only', url: 'http://tauri.localhost/' });
  const document = window.document;
  for (const key of ['document', 'HTMLElement', 'HTMLInputElement', 'HTMLTextAreaElement']) globalThis[key] = window[key];
  const perform = window.eval('(' + source + ')');
  const use = (action, name, value) => perform({ action, name, value });
  const done = (action, name, value) => assert.equal(use(action, name, value).status, 'done', name);
  return { window, document, host: document.querySelector('main'), use, done };
}

test('only unique enabled visible actions run and retained candidates require the exact publication', () => {
  const { document, use } = fixture(`<main><button hidden>Send</button><button disabled>Send</button>
    <button>Send</button><button>Send</button><aside aria-hidden="true"><p>Invisible</p></aside>
    <ol><li><strong>Baker</strong><p>https://work.example/jobs/1</p><button>Prepare application</button></li>
    <li><strong>Baker</strong><p>https://work.example/jobs/2</p><button>Prepare application</button></li></ol></main>`);
  const clicks = [];
  document.addEventListener('click', event => clicks.push(event.target));
  assert.equal(use('press', 'Send').status, 'ambiguous');
  assert.equal(use('candidate', 'Baker', 'https://work.example/jobs/3').status, 'waiting');
  assert.equal(use('text', 'Invisible').status, 'waiting');
  assert.equal(clicks.length, 0);
  assert.equal(use('candidate', 'Baker', 'https://work.example/jobs/2').status, 'done');
  assert.equal(clicks[0], document.querySelector('li:last-child button'));
  const [first, second] = document.querySelectorAll('li button');
  first.textContent = 'Review documents for this vacancy';
  second.textContent = 'Review adoption of this vacancy';
  assert.equal(use('choice', first.textContent, second.textContent).status, 'ambiguous');
  first.disabled = true;
  assert.equal(use('choice', first.textContent, second.textContent).choice, 2);
  assert.equal(clicks.length, 2);
});

test('opening a goal requires the exact ready main h1 and exposes only observed page states', () => {
  const { host, use } = fixture();
  function read(markup) {
    host.innerHTML = markup;
    return JSON.parse(JSON.stringify(use('goal_detail', 'Synthetic goal')));
  }
  const card = '<section class="today-intro"><h1>Today</h1></section><article><h3>Synthetic goal</h3></article>';
  assert.deepEqual(read(card), {status:'waiting',choice:0,page:'today'});
  assert.equal(use('heading','Synthetic goal').status,'done');
  const wrap = (heading, rest) => '<section class="detail"><h1>' + heading + '</h1>' + rest + '</section>';
  assert.deepEqual(read(wrap('Opening goal','<p>Loading saved goal…</p>')), {status:'waiting',choice:0,page:'loading'});
  assert.deepEqual(read(wrap('Goal unavailable','<p>This goal could not be found. Your saved work has not been changed.</p>')),
    {status:'unavailable',choice:0,page:'missing'});
  assert.deepEqual(read(wrap('Goal unavailable','<p>Can’t open this goal right now. Your saved work has not been changed.</p>')),
    {status:'unavailable',choice:0,page:'unavailable'});
  assert.deepEqual(read(wrap('Goal unavailable','<p>Other text</p>')), {status:'waiting',choice:0});
  const ready = '<p>Saved on this device</p><button>Open agent session</button>';
  assert.deepEqual(read(wrap('Other goal', ready)), {status:'waiting',choice:0});
  assert.deepEqual(read(wrap('Synthetic goal', '<button disabled>Open agent session</button>')), {status:'waiting',choice:0});
  assert.deepEqual(read(wrap('Synthetic goal', ready)), {status:'done',choice:0,page:'detail-ready'});
  assert.equal(read(card + wrap('Synthetic goal', ready)).status, 'ambiguous');
});

test('the actual search form consumes the normal events from its labeled controls', async () => {
  const { mountOnlineDiscovery } = await import('../../src/online-discovery.ts');
  const { host, document, window, done } = fixture();
  const goal = { id: id(1), title: 'Bread making' };
  const connection = { id: id(2), generation: id(3), model: 'Fixture model' };
  const fact = { id: id(4), revision: id(5), kind: 'project', contribution: 'I have experience with sourdough baking.', source: 'Synthetic baking course', confirmedAt: '' };
  let reviewed;
  const service = {
    status: async () => ({ campaigns: [], connections: [connection] }),
    review: async plan => { reviewed = plan; return { plan, effectiveSearchBudget: plan.searchBudget }; },
  };
  const view = mountOnlineDiscovery(host, { goal, makeId: () => id(6), service, connections() {}, back() {},
    profile: { list: async () => ({ ok: true, value: [fact] }) } });
  try {
    await settle();
    done('fill', 'Search query', 'Baking position');
    done('fill', 'Limit to domains (optional, comma separated)', 'boards.greenhouse.io');
    done('select', 'Discovery connection', connection.model);
    done('fill', 'Maximum leads per run', '1');
    done('check', 'Automatically process supported official postings after each search');
    done('check', 'Assess vacancies against my criteria');
    done('select', 'Compare', 'Skill or experience');
    done('fill', 'Skill to compare with your contributions', 'sourdough baking');
    await settle();
    done('check', fact.contribution + ' — ' + fact.source);
    done('press', 'Review search');
    await settle();
    done('heading', 'Review online search');
    assert.equal(reviewed.query, 'Baking position');
    assert.equal(reviewed.maxCandidates, 1);
    assert.deepEqual(reviewed.allowedDomains, ['boards.greenhouse.io']);
    assert.equal(reviewed.sourcePolicy, 'official_boards_v1');
    assert.deepEqual(reviewed.matching.selectedFacts, [{ id: fact.id, revision: fact.revision }]);
  } finally { view.dispose(); window.close(); }
});

test('each original keeps its distinct role through packet component replacement', async () => {
  const { createCampaignPacket } = await import('../../src/campaign-document-packet.ts');
  const { host, window, document, done } = fixture();
  const files = ['pdf', 'docx'].map((format, i) => ({
    fileVersionId: id(40 + i), filename: 'original.' + format, format, interpretation: 'document',
    contentDigest: String(i).repeat(64), byteLength: 10, parentVersionId: null,
  }));
  const available = value => ({ outcome: 'available', value });
  let selected;
  const context = { campaignId: id(1), assessmentId: id(2), selection: { goalId: id(3), vacancyId: id(4), postingIndex: null, revision: 'a'.repeat(64) } };
  const view = createCampaignPacket({ context, announce() {}, onBack() {}, service: {
    documents: async () => available({ documents: files, nextBefore: null }),
    list: async () => available({ packets: [], nextBefore: null }),
    review: async (_context, members) => { selected = members; return { outcome: 'unavailable' }; },
  } });
  try {
    view.mount(host); await settle();
    done('heading', 'Prepare documents');
    done('check', 'original.pdf · PDF');
    done('select', 'Use original.pdf as', 'CV');
    done('check', 'original.docx · DOCX');
    done('select', 'Use original.docx as', 'Cover letter');
    done('press', 'Review selected documents');
    await settle();
    assert.deepEqual(selected.map(m => [m.fileVersionId, m.role]),
      [[files[0].fileVersionId, 'cv'], [files[1].fileVersionId, 'cover_letter']]);
  } finally { view.dispose(); window.close(); }
});

test('ordinary Gmail form, individual approval, send and reopened receipt use visible controls', async () => {
  const { mountAgentSession } = await import('../../src/agent-session.ts');
  const goal = { id: id(1), title: 'Bread making' };
  const account = { id: id(2), generation: id(3), label: 'sender@example.invalid' };
  const packet = { campaignId: id(5), operation: { packetVersionId: id(6), reviewDigest: 'a'.repeat(64) } };
  const snapshot = { goalId: goal.id, revision: 0, context: { note: '', selectedVacancy: null, selectedVacancyId: null },
    plan: [], events: [], vacancies: [], assessment: null, packet: null, applications: [], turns: [] };
  const steps = [];
  const adapter = {
    read: async () => ({ ok: true, value: structuredClone(snapshot) }),
    mutate: async (_identity, mutation) => {
      const step = mutation.action?.kind || mutation.command;
      steps.push(step);
      if (step === 'review_application') {
        const draft = mutation.action;
        assert.deepEqual(draft.campaignPacket, packet);
        assert.equal(draft.recipient, 'hiring@example.invalid');
        assert.equal(draft.accountGeneration, account.generation);
        assert.equal(draft.subject, 'Synthetic application');
        assert.equal(draft.body, 'Fixture message');
        snapshot.applications = [{ id: id(8), status: 'review', reviewDigest: 'b'.repeat(64), mandateId: null, receipt: null,
          review: { ...draft, accountLabel: account.label, vacancyTitle: 'Baker', attachments: [], campaignMail: {
            packet, sourceUrl: 'https://work.example/jobs/1', excerpt: 'Fixture email application' } } }];
      } else if (step === 'approve_application') {
        Object.assign(snapshot.applications[0], { status: 'approved', mandateId: id(9) });
      } else {
        assert.equal(step, 'send_goal_agent_application');
        Object.assign(snapshot.applications[0], { status: 'sent', receipt: { providerRef: 'fixture-only', settledAt: '2026-01-01' } });
      }
      snapshot.revision++;
      return { ok: true, value: structuredClone(snapshot) };
    },
  };
  function open(campaignMail) {
    const app = fixture();
    const view = mountAgentSession(app.host, { goal, adapter, makeId: () => id(10 + steps.length),
      readChoices: async () => ({ accounts: [account], models: [] }), view: { campaignMail },
      back() {}, connections() {}, inbox() {}, online() {}, panta() {}, assess() {}, packet() {} });
    return { ...app, close() { view.dispose(); app.window.close(); } };
  }
  const first = open({ packet, title: 'Baker' });
  try {
    await settle();
    first.done('select', 'Gmail account', account.label);
    first.done('fill', 'Application email published on the vacancy', 'hiring@example.invalid');
    first.done('fill', 'Subject', 'Synthetic application');
    first.done('fill', 'Message', 'Fixture message');
    first.done('press', 'Review application'); await settle();
    first.done('text', 'Ready for review');
    first.done('press', 'Approve this application'); await settle();
    first.done('text', 'Approved to send');
    first.done('press', 'Send approved application'); await settle();
    first.done('text', 'Gmail accepted the application');
  } finally { first.close(); }
  const reopened = open();
  try {
    await settle();
    reopened.done('text', 'Gmail accepted the application');
    assert.equal(reopened.use('press', 'Send approved application').status, 'waiting');
    assert.deepEqual(steps, ['review_application', 'approve_application', 'send_goal_agent_application']);
  } finally { reopened.close(); }
});
