import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { registerHooks, stripTypeScriptTypes } from 'node:module';
import test from 'node:test';
import { JSDOM } from 'jsdom';

// Load the product's Vite-style imports and TypeScript parameter properties in memory.
const productRoot = new URL('../../src/', import.meta.url).href;
registerHooks({ resolve(specifier, context, next) {
  if (specifier.endsWith('.css')) return { url: 'data:text/javascript,export default null', shortCircuit: true };
  if (specifier.endsWith('.png') || specifier.endsWith('.md?raw')) {
    const asset = new URL(specifier.split('?')[0], context.parentURL);
    const value = specifier.endsWith('?raw') ? readFileSync(asset, 'utf8') : asset.href;
    return { url: 'data:text/javascript,' + encodeURIComponent('export default ' + JSON.stringify(value)), shortCircuit: true };
  }
  if (specifier.startsWith('.') && context.parentURL?.endsWith('.ts') && !/\.[a-z]+$/u.test(specifier)) {
    return next(specifier + '.ts', context);
  }
  return next(specifier, context);
}, load(url, context, next) {
  if (url.startsWith(productRoot) && url.endsWith('.ts')) {
    return { format: 'module', source: stripTypeScriptTypes(readFileSync(new URL(url), 'utf8'), { mode: 'transform' }), shortCircuit: true };
  }
  return next(url, context);
} });
const source = readFileSync(new URL('./dom-controls.js', import.meta.url), 'utf8');
const id = n => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
const settle = () => new Promise(resolve => setImmediate(resolve));
function fixture(markup = '<main></main>') {
  const { window } = new JSDOM(markup, { runScripts: 'outside-only', url: 'http://tauri.localhost/' });
  const document = window.document;
  for (const key of ['window', 'document', 'Element', 'HTMLElement', 'HTMLFormElement', 'HTMLInputElement', 'HTMLTextAreaElement']) globalThis[key] = window[key];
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

test('a saved packet goes through channel review, individual Gmail approval and send, then reopens from Today', async () => {
  const goal = { id: id(1), title: 'Bread making', aim: null, createdAt: '2026-01-01T10:00:00Z' };
  const account = { id: id(2), generation: id(3), label: 'sender@example.invalid' };
  const officialIdentity = { authority: 'greenhouse', tenant: 'example-bakery', postingId: '42' };
  const candidate = { campaignId: id(5), assessmentId: id(4), candidateDigest: 'd'.repeat(64),
    title: 'Baker', organization: 'Example bakery', officialIdentity };
  const selection = { goalId: goal.id, vacancyId: id(7), postingIndex: null, revision: 'e'.repeat(64) };
  const operation = { packetVersionId: id(6), reviewDigest: 'a'.repeat(64) };
  const packet = { campaignId: candidate.campaignId, assessmentId: candidate.assessmentId, operation };
  const observation = { verificationId: id(11), responseSha256: '1'.repeat(64), contentSha256: '2'.repeat(64), textSha256: '3'.repeat(64) };
  const members = [
    { role: 'cover_letter', fileVersionId: id(20), filename: 'original.docx', contentDigest: '4'.repeat(64) },
    { role: 'cv', fileVersionId: id(21), filename: 'original.pdf', contentDigest: '5'.repeat(64) },
  ];
  const saved = { operation, state: 'saved', binding: {
    campaignId: candidate.campaignId, assessmentId: candidate.assessmentId, selection, members,
    eligibility: { goalId: goal.id, assessmentId: candidate.assessmentId, vacancySourceIdentity: officialIdentity,
      observationRevision: { identity: officialIdentity, ...observation }, selectedFacts: [] },
    source: { goalId: goal.id, vacancyId: selection.vacancyId, listingTitle: candidate.title, officialSource: { ...officialIdentity, ...observation } },
  } };
  const documentActions = [];
  async function documents(command, { input } = {}) {
    if (command === 'list_career_documents') return { documents: [], nextBefore: null };
    if (command === 'list_campaign_document_packets') return { packets: [saved], nextBefore: null };
    if (command === 'present_campaign_document_packet') {
      assert.deepEqual(input.operation, operation);
      documentActions.push('present');
      return saved;
    }
    assert.equal(command, 'manage_goal_packet_candidate');
    assert.equal(input.goalId, goal.id);
    documentActions.push(input.action);
    if (input.action === 'list') return { version: 1, status: 'candidates', goalId: goal.id, candidates: [candidate], nextBefore: null };
    assert.deepEqual(input, { version: 1, action: 'adopt', goalId: goal.id, campaignId: candidate.campaignId,
      assessmentId: candidate.assessmentId, candidateDigest: candidate.candidateDigest });
    return { ...input, status: 'adopted', vacancyId: selection.vacancyId, selection, eligibility: { vacancySourceIdentity: officialIdentity } };
  }
  const snapshot = { goalId: goal.id, revision: 0, context: { note: '', selectedVacancy: null, selectedVacancyId: null },
    plan: [], events: [], vacancies: [], assessment: null, packet: null, applications: [], turns: [] };
  const steps = [];
  const adapter = {
    read: async goalId => { assert.equal(goalId, goal.id); return { ok: true, value: structuredClone(snapshot) }; },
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
          review: { ...draft, accountLabel: account.label, vacancyTitle: candidate.title, packetVersion: 1,
            attachments: members.map((m, i) => ({ name: m.filename, sha256: m.contentDigest, bytes: 42 + i })),
            campaignMail: { packet, sourceUrl: 'https://boards.greenhouse.io/example-bakery/jobs/42', excerpt: 'Fixture email application' } } }];
      } else if (step === 'approve_application') {
        assert.deepEqual(mutation.action, { kind: step, applicationId: id(8), reviewDigest: 'b'.repeat(64) });
        Object.assign(snapshot.applications[0], { status: 'approved', mandateId: id(9) });
      } else {
        assert.equal(step, 'send_goal_agent_application');
        assert.equal(mutation.applicationId, id(8));
        assert.equal(mutation.mandateId, id(9));
        Object.assign(snapshot.applications[0], { status: 'sent', receipt: { providerRef: 'fixture-only', settledAt: '2026-01-01' } });
      }
      snapshot.revision++;
      return { ok: true, value: structuredClone(snapshot) };
    },
  };
  async function open() {
    const app = fixture();
    const { mountApp } = await import('../../src/main.ts');
    const view = mountApp(app.host, {
      entrance: false, makeId: () => id(30 + steps.length),
      adapter: { today: async () => ({ ok: true, value: goal }), get: async goalId => {
        assert.equal(goalId, goal.id); return { ok: true, value: goal };
      } },
      careerDocumentsInvoke: documents, agentAdapter: adapter,
      readAgentChoices: async () => ({ accounts: [account], models: [] }),
      companionInvoke: async command => { assert.equal(command, 'get_companion_application_context');
        return { revision: 0, attempt: null, channelReview: null, reference: null, inspectionId: null }; },
    });
    const close = () => { view.dispose(); app.window.close(); };
    try {
      await settle(); app.done('heading', 'Today'); app.done('press', 'Open goal');
      await settle(); app.done('goal_detail', goal.title); app.done('press', 'Open agent session');
      await settle(); app.done('heading', 'Agent session');
      return { ...app, close };
    } catch (error) { close(); throw error; }
  }
  function checkAttachments(app) {
    const labels = Array.from(app.document.querySelectorAll('article.agent-record li'), li => li.textContent);
    assert.deepEqual(labels, members.map((m, i) => m.filename + ' · ' + (42 + i) + ' bytes · SHA-256 ' + m.contentDigest));
  }
  const first = await open();
  try {
    first.done('press', 'Review campaign documents'); await settle();
    first.done('press', 'Baker · Example bakery · Publication greenhouse / example-bakery / 42'); await settle();
    const names = members.map(m => m.filename + ' (' + m.contentDigest.slice(0, 12) + ')').join(', ');
    first.done('press', 'Open saved for ' + names); await settle();
    first.done('heading', 'Saved packet');
    first.done('press', 'Review application channels'); await settle();
    first.done('heading', 'Apply to this opportunity'); first.done('press', 'Review with Gmail'); await settle();
    assert.deepEqual(documentActions, ['list', 'adopt', 'present']);
    assert.deepEqual(steps, []);
    first.done('select', 'Gmail account', account.label);
    first.done('fill', 'Application email published on the vacancy', 'hiring@example.invalid');
    first.done('fill', 'Subject', 'Synthetic application');
    first.done('fill', 'Message', 'Fixture message');
    first.done('press', 'Review application'); await settle();
    first.done('text', 'Ready for review');
    checkAttachments(first);
    first.done('press', 'Approve this application'); await settle();
    first.done('text', 'Approved to send');
    checkAttachments(first);
    first.done('press', 'Send approved application'); await settle();
    first.done('text', 'Gmail accepted the application');
  } finally { first.close(); }
  const reopened = await open();
  try {
    await settle();
    reopened.done('text', 'Gmail accepted the application');
    checkAttachments(reopened);
    assert.equal(reopened.document.querySelector('article.agent-record').textContent.includes('fixture-only'), true);
    assert.equal(reopened.use('press', 'Send approved application').status, 'waiting');
    assert.deepEqual(steps, ['review_application', 'approve_application', 'send_goal_agent_application']);
  } finally { reopened.close(); }
});
