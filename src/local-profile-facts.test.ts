import { describe, expect, it, vi } from 'vitest';
import { createProfileAdapter, validateFact, type ConfirmationIntent, type Fact } from './local-profile-facts';
const id='123e4567-e89b-42d3-a456-426614174000';
const newer='123e4567-e89b-42d3-a456-426614174001';
const fact: Fact={id,revision:id,kind:'project',contribution:'Built a map',source:'Course report',confirmedAt:'2026-11-29T13:40:00.123Z'};
const input: ConfirmationIntent={requestId:id,factId:null,expectedRevision:null,kind:'project',contribution:'Built a map',source:'Course report'};
const receipt={requestId:id,factId:id,baseRevision:null,resultRevision:id,confirmedAt:fact.confirmedAt};
const committed={outcome:'committed',receipt,currentFact:fact};
const deferred=<T>()=>{let resolve!:(v:T)=>void;const promise=new Promise<T>(r=>{resolve=r;});return {promise,resolve};};

describe('profile IPC boundary',()=>{
  it('normalizes scalar text and rejects invalid contributions and multiline sources',()=>{
    expect(validateFact('project','  One\r\nTwo  ',' Report ')).toEqual({ok:true,kind:'project',contribution:'One\nTwo',source:'Report'});
    expect(validateFact('project','', 'Report')).toMatchObject({ok:false,field:'contribution'});
    expect(validateFact('employment','Worked','x\ny')).toMatchObject({ok:false,field:'source'});
    expect(validateFact('project','\ud800','Report')).toMatchObject({ok:false,field:'contribution'});
    expect(validateFact('project','😀'.repeat(2001),'Report')).toMatchObject({ok:false,field:'contribution'});
  });
  it('trims Unicode whitespace while preserving byte order marks in confirmed fact fields', () => {
    const contribution = '\u0085\uFEFF混合\u2003 text\r\nline\r🧪\uFEFF\u3000';
    expect(validateFact('project', contribution, '\u0085\uFEFF evidence \uFEFF\u2029')).toEqual({
      ok: true, kind: 'project', contribution: '\uFEFF混合\u2003 text\nline\n🧪\uFEFF', source: '\uFEFF evidence \uFEFF',
    });
    expect(validateFact('project', '\u0085\u3000', 'record')).toMatchObject({ ok: false, field: 'contribution' });
    expect(validateFact('project', 'fact', '\u0085 \u3000')).toMatchObject({ ok: false, field: 'source' });
  });

  it('distinguishes authoritative empty, valid list, malformed rows and unavailable',async()=>{
    const call=vi.fn().mockResolvedValueOnce({facts:[]}).mockResolvedValueOnce({facts:[fact]}).mockResolvedValueOnce({facts:[fact,fact]}).mockRejectedValueOnce({code:'store_unavailable'});
    const a=createProfileAdapter(call); expect(await a.list()).toEqual({ok:true,value:[]}); expect(await a.list()).toEqual({ok:true,value:[fact]}); expect(await a.list()).toEqual({ok:false}); expect(await a.list()).toEqual({ok:false});
  });
  it('accepts only the exact receipt and target and preserves a later current revision',async()=>{
    const call=vi.fn().mockResolvedValueOnce(committed).mockResolvedValueOnce({...committed,receipt:{...receipt,requestId:newer}}).mockResolvedValueOnce({...committed,currentFact:{...fact,revision:newer,contribution:'Later edit'}});
    const a=createProfileAdapter(call); expect(await a.confirm(input)).toEqual(committed); expect(await a.confirm(input)).toMatchObject({outcome:'failure',code:'save_outcome_unknown',settled:false});
    const later=await a.confirm(input); expect(later).toMatchObject({outcome:'committed',currentFact:{revision:newer,contribution:'Later edit'}});
  });
  it('does not infer settlement from a malformed or uncorrelated native error',async()=>{
    const call=vi.fn().mockRejectedValueOnce({code:'save_not_written',settledRequestId:id}).mockRejectedValueOnce({code:'save_not_written',settledRequestId:newer}).mockRejectedValueOnce(new Error('bridge'));
    const a=createProfileAdapter(call); expect(await a.confirm(input)).toMatchObject({code:'save_not_written',settled:true}); expect(await a.confirm(input)).toMatchObject({code:'save_outcome_unknown',settled:false}); expect(await a.confirm(input)).toMatchObject({code:'save_outcome_unknown',settled:false});
  });
  it('recognizes only exact native pre-worker no-write and validation envelopes',async()=>{
    const jsError=Object.assign(new Error('transport'),{code:'save_not_written'});
    const call=vi.fn().mockRejectedValueOnce({code:'save_not_written'}).mockRejectedValueOnce({code:'validation'}).mockRejectedValueOnce({code:'validation',field:'source'})
      .mockRejectedValueOnce({code:'validation',field:'unsupported'}).mockRejectedValueOnce({code:'validation',settledRequestId:newer})
      .mockRejectedValueOnce({code:'save_not_written',settledRequestId:newer}).mockRejectedValueOnce({code:'save_not_written',extra:true}).mockRejectedValueOnce(jsError);
    const a=createProfileAdapter(call);
    expect(await a.confirm(input)).toEqual({outcome:'failure',code:'save_not_written',settled:true});
    expect(await a.confirm(input)).toEqual({outcome:'failure',code:'validation',settled:true});
    expect(await a.confirm(input)).toEqual({outcome:'failure',code:'validation',field:'source',settled:true});
    for(let i=0;i<5;i++) expect(await a.confirm(input)).toEqual({outcome:'failure',code:'save_outcome_unknown',settled:false});
  });
  it('checks one exact target and rejects false base claims',async()=>{
    const call=vi.fn().mockResolvedValueOnce({outcome:'no_receipt',baseMatches:true,currentFact:null}).mockResolvedValueOnce({outcome:'no_receipt',baseMatches:true,currentFact:fact}).mockResolvedValueOnce({...committed,receipt:{...receipt,factId:newer}});
    const a=createProfileAdapter(call); expect(await a.check(input)).toEqual({outcome:'no_receipt',baseMatches:true,currentFact:null}); expect(await a.check(input)).toEqual({outcome:'unavailable'}); expect(await a.check(input)).toEqual({outcome:'unavailable'});
  });
  it('keeps the original confirmation alive beyond a frontend deadline',async()=>{
    vi.useFakeTimers(); try { const pending=deferred<unknown>(); const a=createProfileAdapter(vi.fn().mockReturnValue(pending.promise),10); let finished=false;
      const work=a.confirm(input).then(v=>{finished=true;return v;}); await vi.advanceTimersByTimeAsync(100); expect(finished).toBe(false); pending.resolve(committed); expect(await work).toEqual(committed);
    } finally { vi.useRealTimers(); }
  });
});
