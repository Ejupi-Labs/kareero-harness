import { invoke } from '@tauri-apps/api/core';
import { waitForNativeResponse } from './local-goals';
import { createProfileAdapter, type Fact } from './local-profile-facts';
import type { SourceObservation } from './vacancy-reads';

type Invoke = (name: string, args?: Record<string, unknown>) => Promise<unknown>;
type Value = Record<string, any>;
type Criterion = { label: string; field: 'title' | 'organization' | 'location' | 'employer'; value: string;
  mode: 'required' | 'preferred'; requirement: string; factLine: string };

/** Review each local decision and each separately approved source read. */
export function mountPantaAdvance(host: HTMLElement, goalId: string, source: SourceObservation,
  sourceKey: string, back: () => void, call: Invoke = invoke) {
  const doc = host.ownerDocument;
  const sourceId = source.kind === 'pending' ? source.pendingId : source.kind === 'saved' ? source.vacancyId : '';
  const storageKey = `panta-progress-v1:${goalId}:${sourceKey}:${sourceId}`;
  let checkpoint: Value | null = null;
  try { const raw = doc.defaultView?.localStorage.getItem(storageKey); if (raw) checkpoint = JSON.parse(raw) as Value; } catch { /* unavailable */ }
  if (!checkpoint || typeof checkpoint.contextId !== 'string' || !checkpoint.resume || typeof checkpoint.resume !== 'object') checkpoint = null;
  const checks: Record<string, string> = { context:'local_context', intake:'panta_intake', official:'panta_official', assessment:'panta_assessment', adopted:'panta_adoption_status' };
  if (checkpoint && (!Object.hasOwn(checks, checkpoint.resume.next) || checks[checkpoint.resume.next] !== checkpoint.resume.checkAction
    || !checkpoint.resume.check || checkpoint.resume.check.goalId !== goalId)) checkpoint = null;
  const contextId = checkpoint?.contextId ?? crypto.randomUUID();
  let criteria: Criterion[] = [];
  let profileFacts: Fact[] = [];
  let selectedFacts = new Set<string>();
  let factsAvailable = false;
  let factsGroup: HTMLFieldSetElement | null = null;
  let busy = false;
  let alive = true;
  let step = 'criteria';
  let reviewed: Value | null = null;
  let context: Value | null = null;
  let intake: Value | null = typeof checkpoint?.operationId === 'string' ? { operationId:checkpoint.operationId } : null;
  let verificationId: string | null = typeof checkpoint?.verificationId === 'string' ? checkpoint.verificationId : null;
  let assessmentId: string | null = typeof checkpoint?.assessmentId === 'string' ? checkpoint.assessmentId : null;
  let official: Value | null = null;
  let assessment: Value | null = null;
  let adoption: Value | null = null;
  let pending: { checkAction: string; check: Value; next: string } | null = checkpoint?.resume ?? null;
  let notice = '';
  function remember(resume: typeof pending) {
    try { if (!doc.defaultView) return false; doc.defaultView.localStorage.setItem(storageKey, JSON.stringify({ contextId, operationId:intake?.operationId ?? null, verificationId, assessmentId, resume })); return true; }
    catch { return false; }
  }

  function node<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string) {
    const item = doc.createElement(tag); if (text !== undefined) item.textContent = text; return item;
  }
  function button(label: string, handler: () => void, primary = false) {
    const b = node('button', label); b.type = 'button'; b.className = `button ${primary ? 'button-primary' : 'button-secondary'}`;
    b.disabled = busy; b.addEventListener('click', handler); return b;
  }
  function field(label: string, input: HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement) {
    const wrapper = node('label'); wrapper.append(node('span', label), input); return wrapper;
  }
  function facts(rows: [string, string][]) {
    const dl = node('dl'); dl.className = 'vacancy-facts';
    for (const [label, value] of rows) dl.append(node('dt', label), node('dd', value)); return dl;
  }
  function drawProfileFacts(group: HTMLFieldSetElement) {
    group.replaceChildren(node('legend', 'Profile facts for this evaluation'));
    if (!factsAvailable) group.append(node('p', 'Profile facts are unavailable. Criteria needing them will remain unverified.'));
    else if (!profileFacts.length) group.append(node('p', 'No profile facts are available.'));
    for (const fact of profileFacts) {
      const checkbox=node('input'); checkbox.type='checkbox'; checkbox.checked=selectedFacts.has(fact.id);
      checkbox.addEventListener('change',()=>{ if(checkbox.checked) selectedFacts.add(fact.id); else selectedFacts.delete(fact.id); });
      const label=node('label'); label.append(checkbox,node('span',fact.contribution)); group.append(label);
    }
  }
  async function send(action: string, request: Value): Promise<Value> {
    const reply = await waitForNativeResponse(call('goal_campaign_search', { input: { action, goalId, request } }), 30_000);
    if (!reply || typeof reply !== 'object' || (reply as Value).version !== 1) throw new Error('unavailable');
    return reply as Value;
  }
  async function run(label: string, fn: () => Promise<void>) {
    if (busy) return; busy = true; notice = label; render();
    try { await fn(); if (alive) notice = ''; }
    catch { if (alive) notice = pending ? 'The outcome is not confirmed. Check it before continuing.' : 'Kareero could not complete this step. Check the details and try again.'; }
    finally { busy = false; if (alive) render(); }
  }
  function requestId() { return crypto.randomUUID(); }
  function until() { return Math.floor(Date.now() / 1000) + 3600; }
  function sourceRef() {
    if (source.kind === 'pending') return { goalId, pendingId: source.pendingId, sourceKey };
    if (source.kind === 'saved') return { goalId, vacancyId: source.vacancyId, sourceKey };
    throw new Error('Keep the source first');
  }
  function setResult(next: string, value: Value) {
    const resume = pending;
    if (value.goalId !== undefined && value.goalId !== goalId) throw new Error('wrong goal');
    if (next === 'context' && (value.contextId !== contextId || value.status !== 'authorized' || value.revision !== 1)) throw new Error('wrong context');
    if (next === 'intake' && (value.sourceKind !== 'panta' || value.status !== 'unverified' || value.operationId !== resume?.check.operationId)) throw new Error('wrong source');
    if (next === 'official' && (value.operationId !== intake?.operationId || value.verificationId !== resume?.check.verificationId
      || !['verified','not_dispatched','unavailable','refused','invalid_response','unsupported','needs_review','requires_companion'].includes(value.status))) throw new Error('wrong read');
    if (next === 'assessment' && (value.status !== 'assessed' || value.assessment?.assessmentId !== resume?.check.assessmentId
      || value.assessment?.binding?.goalId !== goalId || value.assessment?.binding?.contextId !== contextId
      || value.assessment?.binding?.operationId !== intake?.operationId || value.assessment?.binding?.verificationId !== verificationId)) throw new Error('wrong assessment');
    if (next === 'adopted' && (value.status !== 'adopted' || value.adoptionId !== resume?.check.adoptionId
      || value.assessmentId !== assessmentId || !Number.isSafeInteger(value.expiresAt) || value.expiresAt < 1 || value.expiresAt > 253402300799)) throw new Error('wrong adoption');
    if (next === 'context') context = value;
    else if (next === 'intake') intake = value;
    else if (next === 'official') { official = value; verificationId = value.verificationId; }
    else if (next === 'assessment') { assessment = value; assessmentId = value.assessment.assessmentId; }
    else if (next === 'adopted') adoption = value;
    pending = null; reviewed = null; step = next; remember(resume);
  }
  async function mutation(action: string, request: Value, checkAction: string, check: Value, next: string) {
    pending = { checkAction, check, next };
    if (!remember(pending)) { pending = null; throw new Error('checkpoint unavailable'); }
    const value = await send(action, request);
    setResult(next, value);
  }
  function render() {
    const section = node('section'); section.className = 'vacancy-assessment';
    const title = node('h2', 'Verify and assess this source'); title.tabIndex = -1; section.append(title);
    const state = node('p', notice); state.setAttribute('role', 'status'); section.append(state);
    if (pending) {
      section.append(node('p', 'An operation may still be finishing. Check the same operation before starting another.'));
      section.append(button('Check outcome', () => void run('Checking…', async () => {
        const current = pending!;
        const result = await send(current.checkAction, current.check);
        if (result.status === 'pending' || result.status === 'uncertain' || result.status === 'absent') throw new Error('pending');
        setResult(current.next, result);
      }), true));
    } else if (step === 'criteria') {
      section.append(node('p', 'Choose the criteria to evaluate locally. The source and its reported location are not yet verified.'));
      const label = node('input'); label.maxLength = 120;
      const fieldSelect = node('select');
      for (const [value, text] of [['title','Position title'], ['organization','Organization'], ['location','Location'], ['employer','Employer requirement and profile fact']]) {
        const option = node('option', text); option.value = value; fieldSelect.append(option);
      }
      const value = node('input'); value.maxLength = 100;
      const requirement = node('input'); requirement.maxLength = 400;
      const factLine = node('input'); factLine.maxLength = 400;
      const mode = node('select'); for (const [v, text] of [['required','Required'], ['preferred','Preferred']]) {
        const option = node('option', text); option.value = v; mode.append(option);
      }
      const add = button('Add criterion', () => {
        const name = label.value.trim(), accepted = value.value.trim();
        if (!name || !accepted || criteria.length >= 24 || (fieldSelect.value === 'employer'
          && (!requirement.value.includes(accepted) || !factLine.value.includes(accepted)))) {
          notice = 'Enter a label and value. For a requirement, the exact value must appear in both sentences.'; render(); return;
        }
        criteria = [...criteria, { label:name, field:fieldSelect.value as Criterion['field'], value:accepted, mode:mode.value as Criterion['mode'],
          requirement:requirement.value.trim(), factLine:factLine.value.trim() }];
        notice = ''; render();
      });
      section.append(field('Criterion label', label), field('Compare against', fieldSelect), field('Accepted exact value', value), field('Importance', mode),
        field('Exact requirement sentence in the source (for employer requirements)', requirement),
        field('Exact line in a selected profile fact (for employer requirements)', factLine), add);
      const list = node('ul'); criteria.forEach((criterion, index) => {
        const li = node('li', `${criterion.label}: ${criterion.value} (${criterion.mode}) `);
        li.append(button('Remove', () => { criteria = criteria.filter((_, n) => n !== index); render(); })); list.append(li);
      }); section.append(list);
      const factGroup = node('fieldset'); factsGroup=factGroup; drawProfileFacts(factGroup);
      section.append(factGroup);
      const marker = node('input'); marker.maxLength = 100;
      section.append(field('Word or phrase that identifies a requirement in this posting', marker));
      const emptyRequirements = node('input'); emptyRequirements.maxLength = 400;
      section.append(field('Exact sentence stating that there are no requirements (only if the posting says so)', emptyRequirements));
      const requirementsHeading = node('input'); requirementsHeading.maxLength = 100;
      section.append(field('Exact requirements section heading (optional)', requirementsHeading));
      section.append(node('p', 'Unrecognized requirements remain for review. A match does not authorize an application.'));
      section.append(button('Review criteria', () => void run('Preparing review…', async () => {
        const obligation = marker.value.trim(); if (!criteria.length || !obligation) throw new Error('criteria');
        const matching = { criteria: criteria.map((c, i) => ({ key:`criterion_${i}`, label:c.label, mode:c.mode,
          rule:c.field==='employer'
            ? {kind:'employer',clauses:[{force:c.mode,phrase:{kind:'exact',text:c.requirement,value:c.value}}],
              factPhrases:[{kind:'exact',text:c.factLine,value:c.value}],factExhaustive:false,
              values:{kind:'choice',terms:[c.value],alternativeSeparator:null}}
            : { kind:'metadata', field:c.field, accepted:c.value, values:{kind:'choice',terms:[c.value],alternativeSeparator:null} } })),
          selectedFacts:profileFacts.filter(f=>selectedFacts.has(f.id)).map(f=>({id:f.id,revision:f.revision})),
          unknownEvidence:'ask', coverage:{headings:requirementsHeading.value.trim() ? [requirementsHeading.value.trim()] : [],
            obligationMarkers:[obligation],contextSentences:[],
            noRequirementsSentences:emptyRequirements.value.trim() ? [emptyRequirements.value.trim()] : []} };
        reviewed = await send('review_local_context', { version:1, requestId:requestId(), goalId, contextId,
          expectedRevision:0, expiresAt:until(), matching }); step = 'review_context';
      }), true));
    } else if (step === 'review_context' && reviewed) {
      section.append(node('p', 'Review the criteria before saving this local evaluation context.'));
      section.append(facts(criteria.map(c => [c.label, `${c.value} · ${c.mode}`])));
      for (const c of criteria.filter(c=>c.field==='employer')) section.append(facts([['Requirement sentence',c.requirement],['Profile fact line',c.factLine]]));
      for (const fact of profileFacts.filter(f=>selectedFacts.has(f.id))) section.append(facts([['Selected profile fact',fact.contribution]]));
      section.append(facts([['Requirement wording', String(reviewed.input?.matching?.coverage?.obligationMarkers?.[0] ?? '')]]));
      if (reviewed.input?.matching?.coverage?.noRequirementsSentences?.length) section.append(facts([['Exact no-requirements sentence', String(reviewed.input.matching.coverage.noRequirementsSentences[0])]]));
      for (const heading of reviewed.input?.matching?.coverage?.headings ?? []) section.append(facts([['Requirements heading',String(heading)]]));
      section.append(button('Save criteria', () => void run('Saving criteria…', async () => {
        const request = {version:1,requestId:requestId(),goalId,contextId,expectedRevision:0,reviewId:reviewed!.reviewId,reviewDigest:reviewed!.reviewDigest};
        await mutation('authorize_local_context',request,'local_context',{version:1,goalId,contextId},'context');
      }), true));
    } else if (step === 'context' && context) {
      section.append(node('p', 'Criteria saved. Review the retained source before proceeding.'));
      section.append(button('Review source', () => void run('Preparing source review…', async () => {
        reviewed = await send('review_panta_intake',{version:1,requestId:requestId(),goalId,
          scope:{kind:'local',contextId,expectedRevision:context!.revision},source:sourceRef(),expiresAt:until()}); step='review_intake';
      }), true));
    } else if (step === 'review_intake' && reviewed) {
      section.append(node('p', 'Panta reported this source. Saving the reference does not verify it or contact the site.'));
      section.append(facts([['Source',String(reviewed.anchor?.sourceUrl ?? '')],['Title',String(reviewed.anchor?.title ?? '')]]));
      section.append(button('Keep for verification', () => void run('Saving source reference…', async () => {
        const id=requestId(); const request={version:1,requestId:id,goalId,reviewId:reviewed!.reviewId,reviewDigest:reviewed!.reviewDigest};
        await mutation('authorize_panta_intake',request,'panta_intake',{version:1,goalId,operationId:id},'intake');
      }), true));
    } else if (step === 'intake' && intake) {
      section.append(node('p', 'Source kept as unverified. Review the official read before contacting the provider.'));
      section.append(button('Review official source', () => void run('Preparing official read…', async () => {
        reviewed=await send('review_panta_official',{version:1,goalId,operationId:intake!.operationId}); step='review_official';
      }), true));
    } else if (step === 'review_official' && reviewed && intake) {
      section.append(node('p', 'This permits one read of the official provider. It does not send an application.'));
      section.append(facts([['Source',String(reviewed.sourceUrl)],['Request',String(reviewed.requestUrl ?? reviewed.apiUrl)],['Provider',String(reviewed.authority)],['Publication',String(reviewed.postingId)]]));
      section.append(button('Read official source', () => void run('Reading official source…', async () => {
        const id=requestId(); const request={version:1,requestId:id,goalId,operationId:intake!.operationId,reviewDigest:reviewed!.reviewDigest};
        await mutation('read_panta_official',request,'panta_official',{version:1,goalId,operationId:intake!.operationId,verificationId:id},'official');
      }), true));
    } else if (step === 'official' && official && intake) {
      section.append(node('p', `Official read: ${String(official.status)}.`));
      if (official.status === 'verified') {
        section.append(node('h3',String(official.observation?.title ?? 'Verified publication')));
        section.append(node('p',String(official.observation?.text ?? '')));
        if (official.observation?.applicationEmail?.mailbox && official.observation.applicationEmail.excerpt) {
          section.append(facts([['Application email advertised in this posting',String(official.observation.applicationEmail.mailbox)],
            ['Published instruction',String(official.observation.applicationEmail.excerpt)]]));
          section.append(node('p', 'This evidence does not authorize an email. Review the recipient and application separately.'));
        }
        if (official.applicationUrl) section.append(node('p',`Application link reported by provider: ${String(official.applicationUrl)}. This has not been approved for submission.`));
        if (Array.isArray(official.genericChannels?.candidates) && official.genericChannels.candidates.length) {
          section.append(node('h4', 'Channels reported by the page'));
          section.append(node('p', 'These are unverified page claims. A contact hint or direct-apply flag does not authorize an application.'));
          section.append(facts([['Source',String(official.sourceUrl)],['Evidence digest',String(official.genericChannels.scriptSha256)]]));
          for (const candidate of official.genericChannels.candidates) section.append(node('p', `${String(candidate.kind)}: ${String(candidate.value)} · ${String(candidate.locator)}`));
        }
        if (official.authority === 'job_posting_url_only') section.append(node('p', 'The document was read, but its publisher and vacancy identity still need independent confirmation.'));
        else section.append(button('Review assessment', () => void run('Preparing assessment…', async () => {
          reviewed=await send('review_panta_assessment',{version:1,requestId:requestId(),goalId,operationId:intake!.operationId,
            verificationId:official!.verificationId,expiresAt:until()}); step='review_assessment';
        }), true));
      } else {
        section.append(node('p', 'This result cannot yet be assessed. No application was sent.'));
        section.append(button('Review another source read', () => void run('Reopening criteria…', async () => {
          const check={version:1,goalId,contextId}; pending={checkAction:'local_context',check,next:'context'}; remember(pending);
          setResult('context',await send('local_context',check));
        })));
      }
    } else if (step === 'review_assessment' && reviewed) {
      section.append(node('p', 'Evaluate the verified publication against the saved criteria on this device.'));
      section.append(button('Evaluate', () => void run('Evaluating…', async () => {
        const id=requestId(); const request={version:1,requestId:id,goalId,reviewId:reviewed!.reviewId,reviewDigest:reviewed!.reviewDigest};
        await mutation('authorize_panta_assessment',request,'panta_assessment',{version:1,goalId,assessmentId:id},'assessment');
      }), true));
    } else if (step === 'assessment' && assessment) {
      section.append(node('p', `Assessment: ${String(assessment.assessment?.status ?? 'unknown')}.`));
      for (const item of assessment.assessment?.findings ?? []) section.append(node('p', `${String(item.label ?? item.key ?? 'Criterion')}: ${String(item.reason ?? 'review')}`));
      if (assessment.assessment?.status === 'eligible') section.append(button('Review shortlist addition', () => void run('Preparing review…', async () => {
        reviewed=await send('review_panta_adoption',{version:1,requestId:requestId(),goalId,assessmentId:assessment!.assessment.assessmentId,expiresAt:until()}); step='review_adoption';
      }), true));
    } else if (step === 'review_adoption' && reviewed) {
      section.append(node('p', 'Add this verified publication to your saved vacancies. This does not send an application.'));
      section.append(button('Add to shortlist', () => void run('Saving vacancy…', async () => {
        const id=requestId(); const request={version:1,requestId:id,goalId,reviewId:reviewed!.reviewId,reviewDigest:reviewed!.reviewDigest};
        await mutation('adopt_panta',request,'panta_adoption_status',{version:1,goalId,adoptionId:id},'adopted');
      }), true));
    } else if (step === 'adopted' && adoption) {
      section.append(node('p', 'Added to saved vacancies. Choose Prepare application in the goal’s Campaign shortlist or Review campaign documents in the agent session. No application has been sent.'));
      section.append(node('p', `Shortlist authorization expires ${new Date(adoption.expiresAt * 1000).toISOString()}.`));
      if (Date.now() >= adoption.expiresAt * 1000 && assessmentId) section.append(button('Review shortlist authorization again', () => void run('Reopening assessment…', async () => {
        const check={version:1,goalId,assessmentId}; pending={checkAction:'panta_assessment',check,next:'assessment'}; remember(pending);
        setResult('assessment',await send('panta_assessment',check));
      })));
    }
    section.append(button('Back to sources', back)); host.replaceChildren(section);
  }
  render();
  void createProfileAdapter(call).list().then(result => { if (!alive) return; if (result.ok) { profileFacts=result.value; factsAvailable=true; } if (step==='criteria' && factsGroup?.isConnected) drawProfileFacts(factsGroup); });
  return { dispose() { alive=false; host.replaceChildren(); } };
}
