// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountPantaAdvance } from './panta-advance';

const goal='123e4567-e89b-42d3-a456-426614174000';
const source={kind:'pending' as const,pendingId:'a'.repeat(64)};
const sourceKey='b'.repeat(64);
const flush=async()=>{ for(let i=0;i<15;i++) await Promise.resolve(); };
afterEach(()=>{localStorage.clear();document.body.replaceChildren();vi.restoreAllMocks();});

it('keeps criteria, intake, official read and assessment behind separate reviews',async()=>{
  const actions:string[]=[];
  let contextId='', operationId='', verificationId='';
  const call=vi.fn(async (_:string,args?:Record<string,unknown>)=>{
    if (_ === 'list_profile_facts') return {facts:[]};
    const {action,request}=args!.input as {action:string,request:Record<string,any>}; actions.push(action);
    const common={version:1,goalId:goal};
    switch(action){
      case 'review_local_context': return {...common,status:'review',reviewId:request.requestId,reviewDigest:'c'.repeat(64),input:request};
      case 'authorize_local_context': contextId=request.contextId; return {...common,status:'authorized',contextId,revision:1};
      case 'review_panta_intake': return {...common,status:'review',reviewId:request.requestId,reviewDigest:'d'.repeat(64),anchor:{sourceUrl:'https://jobs.example.org/fixture',title:'Synthetic role'}};
      case 'authorize_panta_intake': operationId=request.requestId; return {...common,status:'unverified',sourceKind:'panta',operationId};
      case 'review_panta_official': return {...common,status:'review',reviewDigest:'e'.repeat(64),sourceUrl:'https://jobs.example.org/fixture',apiUrl:'https://api.example.org/fixture',authority:'lever',postingId:'fixture'};
      case 'read_panta_official': verificationId=request.requestId; return {...common,status:'verified',operationId:request.operationId,verificationId,observation:{title:'Synthetic role',text:'Synthetic evidence.',applicationEmail:{mailbox:'jobs@example.invalid',excerpt:'Send your CV to jobs@example.invalid.'}}};
      case 'review_panta_assessment': return {...common,status:'review',reviewId:request.requestId,reviewDigest:'f'.repeat(64)};
      case 'authorize_panta_assessment': return {...common,status:'assessed',assessment:{assessmentId:request.requestId,binding:{goalId:goal,contextId,operationId,verificationId},status:'needs_review',findings:[]}};
      default: throw new Error('unexpected '+action);
    }
  });
  const root=document.createElement('div');document.body.append(root);
  mountPantaAdvance(root,goal,source,sourceKey,()=>{},call);
  const button=(label:string)=>{const b=[...root.querySelectorAll('button')].find(x=>x.textContent===label);if(!b)throw Error(label);return b;};
  const input=(label:string)=>{const wrap=[...root.querySelectorAll('label')].find(x=>x.textContent?.startsWith(label));const el=wrap?.querySelector('input');if(!el)throw Error(label);return el;};
  input('Criterion label').value='Location';input('Accepted exact value').value='Example place';button('Add criterion').click();
  input('Word or phrase').value='required';button('Review criteria').click();await flush();
  expect(actions).toEqual(['review_local_context']);
  button('Save criteria').click();await flush();button('Review source').click();await flush();
  expect(actions).not.toContain('read_panta_official');
  button('Keep for verification').click();await flush();button('Review official source').click();await flush();
  expect(actions).not.toContain('read_panta_official');
  button('Read official source').click();await flush();expect(actions.filter(x=>x==='read_panta_official')).toHaveLength(1);
  expect(root.textContent).toContain('jobs@example.invalid');expect(root.textContent).toContain('does not authorize an email');
  button('Review assessment').click();await flush();button('Evaluate').click();await flush();
  expect(root.textContent).toContain('needs_review');expect(root.textContent).not.toContain('Add to shortlist');
  expect(actions).not.toContain('adopt_panta');
});

it('reopens a lost result through the same passive receipt without issuing a read',async()=>{
  const operationId=crypto.randomUUID(), verificationId=crypto.randomUUID(), contextId=crypto.randomUUID();
  localStorage.setItem(`panta-progress-v1:${goal}:${sourceKey}:${source.pendingId}`,JSON.stringify({contextId,operationId,
    resume:{next:'official',checkAction:'panta_official',check:{version:1,goalId:goal,operationId,verificationId}}}));
  const call=vi.fn(async (_:string,args?:Record<string,unknown>)=>{
    if (_ === 'list_profile_facts') return {facts:[]};
    const request=args!.input as {action:string};
    expect(request.action).toBe('panta_official');
    return {version:1,goalId:goal,status:'verified',operationId,verificationId,observation:{title:'Synthetic role',text:'Saved evidence.'}};
  });
  const root=document.createElement('div');document.body.append(root);
  mountPantaAdvance(root,goal,source,sourceKey,()=>{},call);
  expect(root.textContent).toContain('Check the same operation');
  [...root.querySelectorAll('button')].find(x=>x.textContent==='Check outcome')!.click();await flush();
  expect(call.mock.calls.filter(([name])=>name==='goal_campaign_search')).toHaveLength(1);expect(root.textContent).toContain('Saved evidence.');
});

it('does not execute a forged mutating action from the saved checkpoint',async()=>{
  localStorage.setItem(`panta-progress-v1:${goal}:${sourceKey}:${source.pendingId}`,JSON.stringify({contextId:crypto.randomUUID(),
    resume:{next:'adopted',checkAction:'adopt_panta',check:{goalId:goal}}}));
  const call=vi.fn(async (_name:string)=>({facts:[]}));const root=document.createElement('div');document.body.append(root);
  mountPantaAdvance(root,goal,source,sourceKey,()=>{},call);
  expect(root.textContent).toContain('Choose the criteria');expect(call.mock.calls.filter(([name])=>name==='goal_campaign_search')).toHaveLength(0);
});

it('offers a new review after expiry without replaying adoption',async()=>{
  const contextId=crypto.randomUUID(),operationId=crypto.randomUUID(),verificationId=crypto.randomUUID(),assessmentId=crypto.randomUUID(),adoptionId=crypto.randomUUID();
  localStorage.setItem(`panta-progress-v1:${goal}:${sourceKey}:${source.pendingId}`,JSON.stringify({contextId,operationId,verificationId,assessmentId,
    resume:{next:'adopted',checkAction:'panta_adoption_status',check:{version:1,goalId:goal,adoptionId}}}));
  const actions:string[]=[];
  const call=vi.fn(async (name:string,args?:Record<string,unknown>)=>{
    if(name==='list_profile_facts')return {facts:[]};
    const {action}=args!.input as {action:string};actions.push(action);
    if(action==='panta_adoption_status')return {version:1,status:'adopted',goalId:goal,adoptionId,assessmentId,expiresAt:1};
    if(action==='panta_assessment')return {version:1,status:'assessed',assessment:{assessmentId,binding:{goalId:goal,contextId,operationId,verificationId},status:'eligible',findings:[]}};
    throw Error(action);
  });
  const root=document.createElement('div');document.body.append(root);
  mountPantaAdvance(root,goal,source,sourceKey,()=>{},call);
  const button=(label:string)=>[...root.querySelectorAll('button')].find(x=>x.textContent===label)!;
  button('Check outcome').click();await flush();button('Review shortlist authorization again').click();await flush();
  expect(actions).toEqual(['panta_adoption_status','panta_assessment']);
  expect(root.textContent).toContain('Review shortlist addition');
});

it('allows a deliberate new source review after a settled failure without retrying the read',async()=>{
  const contextId=crypto.randomUUID(),operationId=crypto.randomUUID(),verificationId=crypto.randomUUID();
  localStorage.setItem(`panta-progress-v1:${goal}:${sourceKey}:${source.pendingId}`,JSON.stringify({contextId,operationId,verificationId,
    resume:{next:'official',checkAction:'panta_official',check:{version:1,goalId:goal,operationId,verificationId}}}));
  const actions:string[]=[];
  const call=vi.fn(async (name:string,args?:Record<string,unknown>)=>{
    if(name==='list_profile_facts')return {facts:[]};
    const {action}=args!.input as {action:string};actions.push(action);
    if(action==='panta_official')return {version:1,status:'unavailable',goalId:goal,operationId,verificationId};
    if(action==='local_context')return {version:1,status:'authorized',goalId:goal,contextId,revision:1};
    throw Error(action);
  });
  const root=document.createElement('div');document.body.append(root);
  mountPantaAdvance(root,goal,source,sourceKey,()=>{},call);
  const button=(label:string)=>[...root.querySelectorAll('button')].find(x=>x.textContent===label)!;
  button('Check outcome').click();await flush();button('Review another source read').click();await flush();
  expect(actions).toEqual(['panta_official','local_context']);expect(root.textContent).toContain('Review source');
});

it('binds a user-selected fact and exact source wording without a built-in occupation',async()=>{
  const fact={id:crypto.randomUUID(),revision:crypto.randomUUID(),kind:'employment',contribution:'Skill: glazing',source:'Synthetic',confirmedAt:'2026-01-01T00:00:00.000Z'};
  let review:Record<string,any>|undefined;
  const call=vi.fn(async (name:string,args?:Record<string,unknown>)=>{
    if(name==='list_profile_facts') return {facts:[fact]};
    const request=(args!.input as {request:Record<string,any>}).request; review=request;
    return {version:1,goalId:goal,status:'review',reviewId:request.requestId,reviewDigest:'c'.repeat(64),input:request};
  });
  const root=document.createElement('div');document.body.append(root);
  mountPantaAdvance(root,goal,source,sourceKey,()=>{},call);await flush();
  const input=(label:string)=>[...root.querySelectorAll('label')].find(x=>x.textContent?.startsWith(label))!.querySelector('input')!;
  const button=(label:string)=>[...root.querySelectorAll('button')].find(x=>x.textContent===label)!;
  const select=[...root.querySelectorAll('label')].find(x=>x.textContent?.startsWith('Compare against'))!.querySelector('select')!;
  input('Criterion label').value='Craft';input('Accepted exact value').value='glazing';select.value='employer';
  input('Exact requirement sentence').value='Required: glazing.';input('Exact line in a selected profile fact').value='Skill: glazing';
  root.querySelector<HTMLInputElement>('fieldset input[type=checkbox]')!.click();button('Add criterion').click();
  input('Word or phrase').value='Required';button('Review criteria').click();await flush();
  expect(review?.matching.selectedFacts).toEqual([{id:fact.id,revision:fact.revision}]);
  expect(review?.matching.criteria[0].rule).toMatchObject({kind:'employer',clauses:[{phrase:{text:'Required: glazing.',value:'glazing'}}],factPhrases:[{text:'Skill: glazing',value:'glazing'}]});
});
