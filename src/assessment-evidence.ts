import type { Finding } from './local-assessments';

export type Citation =
  | { kind: 'source_text' | 'source_field'; quote: string; verificationId: string; textSha256: string }
  | { kind: 'profile'; quote: string; fact: { id: string; revision: string } };

export type Requirement = {
  key: string;
  mode: 'required' | 'preferred';
  finding: Finding;
  citations: Citation[];
};

const findingLabel: Record<Finding['outcome'], string> = {
  match: 'Match',
  gap: 'Gap',
  unknown: 'Unknown',
};

export function assessmentEvidence(document: Document) {
  function element<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string, className?: string) {
    const node = document.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (className) node.className = className;
    return node;
  }

  function evidence(citation: Citation) {
    const area = element('div', undefined, 'shortlist-citation');
    const profile = citation.kind === 'profile';
    const label = element('p', profile ? 'Confirmed profile fact' : 'Posting evidence', 'supporting');
    const quote = element('blockquote', citation.quote);
    const reference = element('details', undefined, 'vacancy-evidence');
    reference.append(
      element('summary', 'Evidence reference'),
      element('p', profile ? 'Fact revision ' + citation.fact.revision : 'Observation ' + citation.verificationId),
    );
    if (!profile) reference.append(element('p', 'Text digest ' + citation.textSha256));
    area.append(label, quote, reference);
    return area;
  }

  function requirementRow(requirement: Requirement, heading: 'h4' | 'h5') {
    const { finding, mode, citations } = requirement;
    const row = element('li');
    const terms = element('dl', undefined, 'vacancy-facts');
    terms.append(
      element('dt', 'Requirement'), element('dd', finding.expected),
      element('dt', 'Observed'), element('dd', finding.observed ?? 'Unknown'),
    );
    row.append(
      element(heading, finding.criterion),
      element('p', (mode === 'required' ? 'Required' : 'Preferred') + ' · ' + findingLabel[finding.outcome], 'supporting'),
      terms,
      element('p', finding.reason),
      ...citations.map(evidence),
    );
    if (finding.followUp) row.append(element('p', finding.followUp));
    return row;
  }

  return { evidence, requirementRow };
}
