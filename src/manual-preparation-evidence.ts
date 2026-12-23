import type { EvidenceSource } from './local-assessments';

export function manualPreparationEvidence(doc: Document, source: EvidenceSource): HTMLElement {
  const item = source.manualObservation!;
  const section = doc.createElement('section');
  section.className = 'detail-body manual-listing-evidence';
  const heading = doc.createElement('h3');
  heading.textContent = item.title;
  const facts = doc.createElement('dl');
  facts.className = 'vacancy-facts';
  const pairs = [
    ['Goal', source.goalTitle], ['Source status', 'Source unverified · Entered manually'],
    ['Original posting', item.url], ['Employer', item.employer ?? 'Employer not entered.'],
    ['Entered in Kareero', item.enteredAt], ['Listing ID', item.listingId],
  ];
  for (const [label, value] of pairs) {
    const term = doc.createElement('dt');
    const detail = doc.createElement('dd');
    term.textContent = label;
    detail.textContent = value;
    facts.append(term, detail);
  }
  const excerpt = doc.createElement('h4');
  excerpt.textContent = 'Entered excerpt';
  const text = doc.createElement('p');
  text.textContent = item.excerpt ?? 'No excerpt entered.';
  text.className = 'manual-preparation-excerpt';
  section.append(heading, facts, excerpt, text);
  return section;
}
