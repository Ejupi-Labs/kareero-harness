import assert from 'node:assert/strict';
import test from 'node:test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { compareArrival, ledger } from './switch-goals.mjs';

test('a committed pending entry while B is selected precedes exactly one saved match', () => {
  const temp = mkdtempSync(join(tmpdir(), 'search-arrival-'));
  const db = new DatabaseSync(join(temp, 'goal-search.sqlite3'));
  try {
    db.exec('CREATE TABLE search_runs(sequence,run_id,goal_id,review_id,request,entered_at,outcome);' +
      'CREATE TABLE search_history(run_id,position,kind,recorded_at); CREATE TABLE search_opportunities(source_ref,first_run)');
    const run = '11111111-1111-4111-8111-111111111111', goal = '22222222-2222-4222-8222-222222222222';
    const review = '33333333-3333-4333-8333-333333333333';
    const request = {runId:run,goalId:goal,reviewId:review,tool:'local_listing_fixture_v1',
      fixtureInput:{title:'Environmental data internship',aim:'Use Python to analyze water-quality data'}};
    db.prepare('INSERT INTO search_runs VALUES (1,?,?,?,?,?,NULL)').run(run,goal,review,JSON.stringify(request),'2026-12-02T00:00:00Z');
    const event = db.prepare('INSERT INTO search_history VALUES (?,?,?,?)');
    ['authorized','dispatch_claimed','connector_entered'].forEach((name, i) => event.run(run, i+1, name, '2026-12-02T00:00:00Z'));
    const pending = ledger(temp);
    const completion = '2026-12-02T00:00:08Z';
    const evidence = {fixtureRef:'Local listing fixture / Water Quality Data Intern', title:'Water Quality Data Intern',
      observedAt:'2026-12-01T09:00:00Z', reasons:[{goal:'Environmental data internship',source:'This is an internship.'},
        {goal:'Use Python to analyze water-quality data',source:'Use Python to analyze water sampling records.'}],location:null,pay:null};
    db.prepare('UPDATE search_runs SET outcome=? WHERE run_id=?').run(JSON.stringify({kind:'match', resultCount:1,
      completedAt:completion, observation:evidence}),run);
    event.run(run,4,'outcome_saved',completion);
    db.prepare('INSERT INTO search_opportunities VALUES (?,?)').run(evidence.fixtureRef,run);
    const saved = ledger(temp);
    const view = {ready:true,focus:'GOAL_HEADING',sameFocus:true,focusChanges:0,windowBlurs:0,visibilityChanges:0,announcements:0,foreignResults:0};
    const early = {...view,time:Date.parse(completion)-30}, late = {...view,time:Date.parse(completion)+920};
    const timing = {watchMs:900, readAtMs:Date.parse(completion)+5};
    assert.equal(compareArrival(pending,saved,goal,early,late,timing).entries,1);
    assert.throws(() => compareArrival(saved,saved,goal,early,late,timing));
    assert.throws(() => compareArrival(pending,saved,'other',early,late,timing));
    assert.throws(() => compareArrival(pending,{...saved,id:'replaced'},goal,early,late,timing));
    assert.throws(() => compareArrival(pending,{...saved,events:[...saved.events,...saved.events]},goal,early,late,timing));
    assert.throws(() => compareArrival(pending,saved,goal,late,late,timing));
    assert.throws(() => compareArrival(pending,saved,goal,early,late,{...timing,watchMs:100}));
    assert.throws(() => compareArrival(pending,saved,goal,early,{...late,time:timing.readAtMs+1},timing));
    for (const delta of [{ready:false},{sameFocus:false},{focusChanges:1},{announcements:1},{foreignResults:1},{windowBlurs:1},{visibilityChanges:1}]) {
      assert.throws(() => compareArrival(pending,saved,goal, early, {...late,...delta},timing));
    }
  } finally { db.close(); rmSync(temp,{recursive:true}); }
});
