import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, vi } from 'vitest';
import { draftContext, fixtureId } from './campaign-cv-draft.test-fixture';
import { activateCv, cvControl, flushRestore, openSectionRestoreRoute, renderedSections, sectionRestoreFixture } from './campaign-cv-restore.test-fixture';
import { dragGrip, dragSurface, measureCue, moveMarker } from './campaign-cv-section-drag.test-fixture';
import type { DraftView, FactReference, OrderRequest, OrderSave } from './campaign-cv-draft';
import type { Paragraph } from './campaign-reviewed-material';

type Entry = 'Direct' | 'Agent';
type Section = { label: string; source: string; paragraphs: string[] };
type Ledger = {
  title: string; narrative: string[]; sections: Section[]; membershipCandidate: Section;
  initialOrder: string[]; campaignColdAgentOrder: string[]; retainedPantaColdShortlistOrder: string[];
  wordingCandidate: { section: string; paragraphIndex: number; original: string; effective: string };
};
const ledger: Ledger = JSON.parse(readFileSync(join(process.cwd(), 'src-tauri/tests/fixtures/cv-section-drag/saved-sections.json'), 'utf8'));

function mountedDraft(entry: Entry) {
  const context = entry === 'Direct' ? draftContext : { assessmentId: draftContext.assessmentId,
    selection: draftContext.selection, pantaContextId: fixtureId(938) };
  const { root, before, after } = sectionRestoreFixture(context);
  const sections = [ledger.sections[0], ledger.membershipCandidate, ...ledger.sections.slice(1)];
  const facts = sections.map(({ paragraphs, source }, i) => ({ ...root.draft.facts[0], source,
    id: fixtureId(701 + i), revision: fixtureId(711 + i), contribution: paragraphs.join('\n') }));
  const original = facts.map(({ id, revision }) => ({ id, revision }));
  const at = (label: string) => original[sections.findIndex(section => section.label === label)];
  const row = (ref: FactReference) => facts.find(item => item.id === ref.id)!;
  const target = at(ledger.membershipCandidate.label), wording = ledger.wordingCandidate, edited = at(wording.section);
  const chosen = at(ledger.initialOrder[entry === 'Direct' ? 0 : 3]);
  const included = ledger.initialOrder.map(at);
  const final = (entry === 'Direct' ? ledger.campaignColdAgentOrder : ledger.retainedPantaColdShortlistOrder).map(at);
  const narrative = root.draft.request.narrative!;
  narrative.excerpt = ledger.narrative.join('\n');
  const fixed: Paragraph[] = [{ text: ledger.title, provenance: { kind: 'opportunity' } },
    ...ledger.narrative.map(text => ({ text, provenance: { kind: 'narrative' as const,
      fileVersionId: narrative.fileVersionId, contentDigest: narrative.contentDigest } }))];
  const words = (ref: FactReference, authored = true) => row(ref).contribution.split('\n').map((text, i) =>
    authored && ref.id === edited.id && i === wording.paragraphIndex ? wording.effective : text);
  const paragraphs = (order: FactReference[], authored: boolean): Paragraph[] => [...fixed, ...order.flatMap(ref =>
    words(ref, authored).map(text => ({ text, provenance: { kind: 'fact' as const, ...ref } })))];
  const requested = (order: FactReference[]) => order.map(ref => ({ ...ref, wording: row(ref).contribution }));
  root.draft.facts = facts; root.draft.request.facts = requested(original);
  root.draft.source.listingTitle = ledger.title; root.draft.paragraphs = paragraphs(original, false);
  const block = { source: target, capturedFrom: before.previous!.operation, orderAtOmission: original,
    effectiveParagraphs: ledger.membershipCandidate.paragraphs };
  const project = (view: DraftView, order: FactReference[]) => {
    view.head.order = order;
    const draft = view.review.draft;
    draft.request.narrative = narrative; draft.source = root.draft.source;
    draft.facts = order.map(row); draft.request.facts = requested(order); draft.paragraphs = paragraphs(order, true);
    draft.sectionMembership = { ...draft.sectionMembership!, original, included: order,
      omitted: order.some(ref => ref.id === target.id) ? [] : [block] };
    draft.authoredWording!.edits = [{ anchor: { factId: edited.id, factRevision: edited.revision, emittedOrdinal: wording.paragraphIndex + 1 },
      text: wording.effective, confirmedSourceDigest: '3'.repeat(64), originalTextSha256: '4'.repeat(64) }];
  };
  before.previous!.order = original; project(before, included);
  after.previous = before.head;
  return { root, before, after, target, chosen, original, included, final, project, words, row, fixed };
}

type DirectionState = 'held' | 'enabled' | 'blocked' | 'available';

export async function verifyDropDirectionFocus(entry: Entry, restore: boolean, state: DirectionState, late: boolean) {
  const { root, before, included: [a, b, c, d], target } = mountedDraft(entry);
  const view = await openSectionRestoreRoute(entry, root, () => before, async operation => {
    if (operation === 'list_profile_facts') return { facts: root.draft.facts };
    throw Error(operation);
  });
  const { host } = view;
  try {
    if (restore) {
      activateCv(host, 'restore-section-' + target.id); await flushRestore();
      expect([...host.querySelectorAll<HTMLElement>('[data-cv-grip]')].map(node => node.dataset.cvGrip)).toEqual([target.id]);
    }
    const original = renderedSections(host);
    view.call.mockClear();
    const first = restore ? entry === 'Agent' : entry === 'Direct';
    const moved = restore ? target : b;
    // In a Restore only moving the restored section past a sibling can
    // change that sibling's directional availability.
    const expected: Record<DirectionState, ['up' | 'down', FactReference]> = restore ? first
      ? { held: ['down', d], enabled: ['down', target], blocked: ['down', a], available: ['up', a] }
      : { held: ['up', d], enabled: ['up', target], blocked: ['up', b], available: ['down', d] }
      : first
        ? { held: ['down', d], enabled: ['up', c], blocked: ['up', b], available: ['up', a] }
        : { held: ['up', a], enabled: ['down', c], blocked: ['down', b], available: ['down', d] };
    const [direction, row] = expected[state];
    const key = direction + '-' + row.id, held = () => cvControl(host, key).getAttribute('aria-disabled') === 'true';
    expect(held()).toBe(state === 'held' || state === 'available');
    const drag = dragSurface(host, moved.id);
    try {
      const y = first ? 65 : 60 + 100 * drag.rows.length - 8;
      cvControl(host, late ? 'section-' + moved.id : key).focus();
      drag.start(); drag.move(y);
      if (late) cvControl(host, key).focus();
      const phrase = drag.grip.closest('li')!.querySelector('p')!, occurrence = phrase.dataset.cvParagraph;
      const selection = document.getSelection()!;
      selection.setBaseAndExtent(phrase.firstChild!, 11, phrase.firstChild!, 2);
      const text = selection.toString();
      document.documentElement.scrollTop = 6;
      drag.paint(); drag.paint(); drag.paint();
      expect(moveMarker(host)).toBeTruthy();
      expect(document.activeElement).toBe(cvControl(host, key));
      drag.finish(y);
      const next = original.filter(id => id !== moved.id);
      if (first) next.unshift(moved.id); else next.push(moved.id);
      expect(renderedSections(host)).toEqual(next);
      expect(held()).toBe(state === 'held' || state === 'blocked');
      expect(document.activeElement).toBe(cvControl(host, state === 'blocked' ? 'section-' + row.id : key));
      const nextText = host.querySelector(`[data-cv-paragraph="${occurrence}"]`)!.firstChild;
      expect(selection.anchorNode).toBe(nextText);
      expect(selection.focusNode).toBe(nextText);
      expect([selection.anchorOffset, selection.focusOffset, selection.toString()]).toEqual([11, 2, text]);
      expect(document.documentElement.scrollTop).toBe(6);
      activateCv(host, 'undo');
      expect(renderedSections(host)).toEqual(original);
      expect(cvControl(host, 'undo').getAttribute('aria-disabled')).toBe('true');
      expect(view.call).not.toHaveBeenCalled();
    } finally { drag.dispose(); }
  } finally { view.dispose(); }
}

export async function verifySectionDrag(entry: Entry, restore: boolean) {
  const f = mountedDraft(entry);
  const { root, before, after, target, chosen, included } = f;
  const destination = restore ? entry === 'Direct' ? [...included, target] : [target, ...included] : f.final;
  f.project(after, destination);
  let active = before, staged!: OrderRequest, answer!: () => void;
  const digest = 'd'.repeat(64);
  const material = vi.fn(async (name: string, args?: Record<string, unknown>) => {
    if (name === 'list_profile_facts') return { facts: root.draft.facts };
    if (name === 'stage_campaign_cv_order_save') {
      staged = args!.input as OrderRequest;
      return { request: staged, payloadDigest: digest, outcome: { state: 'pending' } };
    }
    if (name === 'save_campaign_cv_order') {
      expect(args!.input).toEqual({ binding: before.binding, requestId: staged.requestId, payloadDigest: digest });
      return new Promise(resolve => {
        answer = () => {
          const saved: OrderSave = { request: staged, payloadDigest: digest, outcome: { state: 'committed', revision: after.head } };
          after.requests = { saves: [saved], nextBefore: null };
          active = after; resolve(saved);
        };
      });
    }
    throw Error(name);
  });
  const first = await openSectionRestoreRoute(entry, root, () => active, material);
  const read = (host: HTMLElement, order: FactReference[]) => {
    expect(renderedSections(host)).toEqual(order.map(item => item.id));
    const rows = [...host.querySelectorAll<HTMLElement>('.campaign-cv-sections > li')];
    expect(cvControl(host, 'result').textContent).toBe(f.fixed[0].text);
    expect([...host.querySelectorAll('[data-cv-paragraph^="narrative-"]')].map(p => p.textContent)).toEqual(ledger.narrative);
    for (const [i, ref] of order.entries()) {
      const paragraphs = [...rows[i].querySelectorAll<HTMLElement>('[data-cv-paragraph]')];
      expect(paragraphs.map(p => [p.dataset.cvParagraph, p.textContent])).toEqual(f.words(ref).map((text, j) =>
        [ref.id + '-' + ref.revision + '-' + (j + 1), text]));
      expect(rows[i].querySelector('small')?.textContent).toContain(f.row(ref).source + ' · Revision ' + ref.revision);
    }
  };
  const { host } = first;
  const drag = (source: FactReference, wrap = false) => {
    const gesture = dragSurface(host, source.id);
    const y = entry === 'Direct' ? 60 + gesture.rows.length * 100 - 4 : 64;
    try {
      gesture.start();
      if (wrap) measureCue(host, gesture, y, () => 55);
      gesture.move(y);
      expect(moveMarker(host)?.textContent).toContain('Move here');
      expect(moveMarker(host)?.textContent).toContain(wrap ? 'From position 2' : f.row(source).source);
      gesture.finish(y);
    } finally { gesture.dispose(); }
  };
  try {
    read(host, included);
    expect(dragGrip(host, target.id)).toBeNull();
    expect(cvControl(host, 'section-' + included[0].id).textContent).toContain('incoming cartons');
    expect(cvControl(host, 'section-' + included[1].id).textContent).toContain('outgoing cartons');
    expect(cvControl(host, 'omitted-sections').parentElement?.textContent).toContain(ledger.membershipCandidate.paragraphs[0]);
    first.call.mockClear();
    if (restore) {
      activateCv(host, 'restore-section-' + target.id); await flushRestore();
      expect(first.call.mock.calls.map(([name]) => name)).toEqual(['list_profile_facts']);
      first.call.mockClear();
      read(host, f.original);
      expect([...host.querySelectorAll<HTMLElement>('[data-cv-grip]')].map(node => node.dataset.cvGrip)).toEqual([target.id]);
      const originalFact = f.row(target);
      const stale = dragSurface(host, target.id);
      try {
        stale.start(); stale.move(64);
        expect(moveMarker(host)).toBeTruthy();
        originalFact.revision = fixtureId(899);
        stale.finish(64);
      } finally {
        originalFact.revision = target.revision;
        stale.dispose();
      }
      read(host, f.original);
      expect(cvControl(host, 'undo').getAttribute('aria-disabled')).toBe('true');
      drag(target, true); read(host, destination);
      expect(cvControl(host, 'save-restoration').previousElementSibling?.textContent)
        .toContain(entry === 'Direct' ? 'position 5 of 5, after' : 'position 1 of 5, before');
      activateCv(host, 'undo'); read(host, f.original);
      expect(cvControl(host, 'save-restoration')).toBeTruthy();
      expect(cvControl(host, 'order-save')).toBeNull();
      drag(target);
    } else {
      drag(chosen); read(host, destination);
      activateCv(host, 'undo'); read(host, included);
      expect(document.activeElement).toBe(cvControl(host, 'section-' + chosen.id));
      const action = (entry === 'Direct' ? 'down-' : 'up-') + chosen.id;
      for (let i = 1; i <= 3; i++) {
        activateCv(host, action);
        expect(document.activeElement).toBe(cvControl(host, i === 3 ? 'section-' + chosen.id : action));
      }
      read(host, destination);
      for (let i = 0; i < 3; i++) activateCv(host, 'undo');
      read(host, included); drag(chosen);
    }
    read(host, destination);
    expect(first.call).not.toHaveBeenCalled();
    material.mockClear();
    const late = dragSurface(host, restore ? target.id : chosen.id);
    try {
      const y = entry === 'Direct' ? 64 : 60 + late.rows.length * 100 - 4;
      late.start(); late.move(y);
      expect(moveMarker(host)).toBeTruthy();
      activateCv(host, restore ? 'save-restoration' : 'order-save'); await flushRestore();
      expect(moveMarker(host)).toBeNull();
      expect(late.frames.size).toBe(0);
      late.finish(y);
      read(host, destination);
    } finally { late.dispose(); }
    expect(staged).toEqual({ requestId: expect.any(String), binding: before.binding, parent: before.head.operation,
      order: destination, intent: restore ? { kind: 'restore_section', target } : { kind: 'reorder' } });
    if (restore) expect(staged.order.filter(ref => ref.id !== target.id)).toEqual(included);
    expect(host.querySelector('[data-cv-grip]')).toBeNull();
    answer(); await flushRestore();
    read(host, destination);
    expect(cvControl(host, 'order-save').getAttribute('aria-disabled')).toBe('true');
    expect(host.querySelectorAll('[data-cv-grip]')).toHaveLength(destination.length);
    expect(material.mock.calls.map(([name]) => name)).toEqual(['stage_campaign_cv_order_save', 'save_campaign_cv_order']);
  } finally { first.dispose(); }
  material.mockClear();
  const other = await openSectionRestoreRoute(entry === 'Direct' ? 'Agent' : 'Direct', root, () => active, material);
  try {
    read(other.host, destination);
    expect(material.mock.calls.map(([name]) => name)).toEqual(['list_profile_facts']);
    expect(cvControl(other.host, 'order-save').getAttribute('aria-disabled')).toBe('true');
  }
  finally { other.dispose(); }
}
