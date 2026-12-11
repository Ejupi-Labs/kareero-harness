// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountCampaignPacketPicker } from './campaign-packet-picker';

const id=(n:number)=>`123e4567-e89b-42d3-a456-${String(n).padStart(12,'0')}`;
const flush=async()=>{for(let i=0;i<20;i++) await Promise.resolve();};
afterEach(()=>{document.body.replaceChildren();});

it('opens an adopted local Panta candidate without inventing a campaign',async()=>{
  const identity={authority:'lever',tenant:'synthetic',postingId:id(4)};
  const candidate={sourceKind:'panta_local',contextId:id(2),assessmentId:id(3),candidateDigest:'a'.repeat(64),
    title:'Synthetic position',organization:null,officialIdentity:identity};
  const selection={goalId:id(1),vacancyId:'official-synthetic',postingIndex:null,revision:'b'.repeat(64)};
  const observationRevision = { identity, verificationId: id(5), responseSha256: 'c'.repeat(64),
    contentSha256: 'd'.repeat(64), textSha256: 'e'.repeat(64) };
  const call=vi.fn(async (name:string,args?:Record<string,unknown>)=>{
    if(name==='list_career_documents') return {documents:[],nextBefore:null};
    if(name==='list_campaign_document_packets') return {packets:[],nextBefore:null};
    if(name!=='manage_goal_packet_candidate') throw Error(name);
    const input=args!.input as Record<string,unknown>;
    if(input.action==='list') return {version:1,status:'candidates',goalId:id(1),candidates:[candidate],nextBefore:null};
    expect(input).toEqual({version:1,action:'adopt_panta',goalId:id(1),contextId:id(2),assessmentId:id(3),candidateDigest:'a'.repeat(64)});
    return {version:1,status:'adopted',goalId:id(1),...candidate,vacancyId:selection.vacancyId,selection,
      eligibility: { goalId: id(1), assessmentId: candidate.assessmentId, vacancySourceIdentity: identity, observationRevision } };
  });
  const root=document.createElement('div');document.body.append(root);
  mountCampaignPacketPicker(root,{goalId:id(1),onBack:()=>{},announce:()=>{},call});await flush();
  const candidateButton=[...root.querySelectorAll('button')].find(button=>button.textContent?.includes('Synthetic position'));
  expect(candidateButton).toBeDefined();candidateButton!.focus();candidateButton!.click();await flush();
  expect(call.mock.calls.some(([name,args])=>name==='manage_goal_packet_candidate' && (args?.input as {action:string}).action==='adopt_panta')).toBe(true);
  expect(root.textContent).not.toContain('Could not confirm this assessment');
});

it('refuses a selection returned for a different local context',async()=>{
  const identity={authority:'lever',tenant:'synthetic',postingId:id(4)};
  const candidate={sourceKind:'panta_local',contextId:id(2),assessmentId:id(3),candidateDigest:'a'.repeat(64),
    title:'Synthetic position',organization:null,officialIdentity:identity};
  const call=vi.fn(async (name:string,args?:Record<string,unknown>)=>{
    if(name!=='manage_goal_packet_candidate') throw Error(name);
    const input=args!.input as Record<string,unknown>;
    if(input.action==='list')return {version:1,status:'candidates',goalId:id(1),candidates:[candidate],nextBefore:null};
    return {version:1,status:'adopted',goalId:id(1),...candidate,contextId:id(9),vacancyId:'official-synthetic',
      selection:{goalId:id(1),vacancyId:'official-synthetic',postingIndex:null,revision:'b'.repeat(64)},eligibility:{vacancySourceIdentity:identity}};
  });
  const root=document.createElement('div');document.body.append(root);
  mountCampaignPacketPicker(root,{goalId:id(1),onBack:()=>{},announce:()=>{},call});await flush();
  [...root.querySelectorAll('button')].find(button=>button.textContent?.includes('Synthetic position'))!.click();await flush();
  expect(root.textContent).toContain('Could not confirm this assessment');
  expect(call.mock.calls.some(([name])=>name==='list_career_documents')).toBe(false);
});
