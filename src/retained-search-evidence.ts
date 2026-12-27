import type { RetainedHeader } from './retained-search-entry';
import type { RetainedRowAction } from './retained-search-actions';
import type { RetainedLead, RetainedResult, RetainedReview } from './retained-search-requests';
import type { UnresolvedReason } from './vacancy-reads';

type Labels = {
  cantons: Record<string, string>;
  geography: Record<string, string>;
  unresolved: Record<UnresolvedReason, string>;
};

const places = { physical: 'physical_ch', remote_eligible: 'remote_ch_eligible', multi_country: 'multi_country_ch' };
const fields: Record<string, string> = { q: 'Role terms', region: 'Canton', limit: 'Results per page', engagement: 'Engagement' };
let listingHeadingSequence = 0;
const dates = new Intl.DateTimeFormat('en-GB', {
  dateStyle: 'medium', timeStyle: 'medium', timeZone: 'UTC',
});

export function retainedEvidence(doc: Document, labels: Labels) {
  function tag<K extends keyof HTMLElementTagNameMap>(name: K, text = '', style = '') {
    const node = doc.createElement(name);
    if (text) node.textContent = text;
    if (style) node.className = style;
    return node;
  }
  function time(ms: string | number) {
    const date = new Date(Number(ms));
    if (!Number.isFinite(date.getTime())) return tag('span', 'Time unavailable');
    const stamp = tag('time', dates.format(date) + '.' + date.toISOString().slice(-4, -1) + ' UTC');
    stamp.dateTime = date.toISOString();
    return stamp;
  }
  function facts(pairs: [string, string | number][]) {
    const list = tag('dl', '', 'vacancy-facts');
    for (const [label, value] of pairs) list.append(tag('dt', label), tag('dd', String(value)));
    return list;
  }
  function parameters(brief: RetainedHeader['brief']) {
    return [
      brief.canton ? labels.cantons[brief.canton] + ' (' + brief.canton + ')' : 'All cantons',
      brief.location ? labels.geography[places[brief.location]] : 'Any Swiss location',
      brief.internshipOnly ? 'Internships only' : 'All engagements',
    ].join(' · ');
  }
  function identity(header: RetainedHeader) {
    const context = tag('p', 'Panta · ', 'retained-observation');
    context.append(time(header.created), ' · Search ' + header.collection);
    return context;
  }
  function review(parent: HTMLElement, request: RetainedReview) {
    parent.append(tag('p', 'Panta receives these fields for one page in a GET request to https://withpanta.com/api/v1/jobs. Your goal and career profile stay here. Panta can see connection details such as your IP address.'),
      facts(request.fields.map(({ name, value }) =>
        [fields[name] ?? name, name === 'region' ? labels.cantons[value] + ' (' + value + ')' : value])));
    const local = request.brief.location ? labels.geography[request.brief.location] : 'Any Swiss location';
    parent.append(tag('h3', 'Kept only on this device'),
      tag('p', 'Work location · ' + local + '. Kareero applies this filter locally.'),
      tag('p', 'Save the terms, filters and results with this goal. Opening the saved search does not contact Panta.'));
  }

  type Offer = (article: HTMLElement, lead: RetainedLead, kind: RetainedRowAction['kind']) => void;
  function listing(lead: RetainedLead, offer?: Offer, reasons?: UnresolvedReason[]) {
    const article = tag('article', '', 'retained-listing');
    const heading = tag('h4', lead.title);
    heading.id = 'retained-listing-title-' + ++listingHeadingSequence;
    article.setAttribute('aria-labelledby', heading.id);
    article.append(heading, tag('p', [lead.employer ?? 'Employer unknown',
      lead.locationText, lead.employmentType].filter(Boolean).join(' · ')));
    if (reasons?.length) article.append(tag('p', reasons.map(reason => labels.unresolved[reason]).join('. ')));
    const evidence = tag('details', '', 'vacancy-evidence');
    evidence.append(tag('summary', 'Recorded evidence'),
      facts([['Panta listing', lead.listingId], ['Work location', labels.geography[lead.locationClass] ?? lead.locationClass],
        ['Posting address', lead.jobUrl ?? 'Not recorded']]));
    for (const source of lead.sources) {
      const record = tag('div', '', 'vacancy-posting');
      record.append(tag('p', source.sourceName ?? 'Source name unavailable'), facts([
        ['Source address', source.sourceUrl ?? 'Not recorded'],
        ['Source status at the time', source.availability],
        ['Posting reference', source.postingId ?? 'Not recorded'],
      ]));
      evidence.append(record);
    }
    article.append(evidence);
    offer?.(article, lead, reasons ? 'keepSource' : 'saveMatch');
    return article;
  }

  function outcome(parent: HTMLElement, result: RetainedResult, offer?: Offer) {
    if (result.status === 'unresolvedDebit') return 'Page 1 attempt recorded. Whether it was sent is unknown.';
    const observed = tag('p', 'Recorded on this device · ', 'supporting');
    observed.append(time(result.observedMs));
    parent.append(observed);
    if (result.status === 'withdrawn') return 'Page 1 request withdrawn before sending. The attempt still counts.';
    if (result.status !== 'page') {
      if (result.wait.kind === 'indefinite') parent.append(tag('p', 'The hold has no confirmed end time.'));
      if (result.wait.kind === 'until') {
        const until = tag('p', 'No further request before ');
        until.append(time(result.wait.deadlineMs), '.');
        parent.append(until);
      }
      if (result.status === 'transportFailure') return 'Page 1 request handed off for sending. The result is unconfirmed.';
      return result.reason === 'rateLimited' ? 'Panta reported a rate limit on page 1. This attempt still counts.'
        : 'Page 1 returned a response without a usable result. This attempt still counts.';
    }
    const coverage = tag('div', '', 'retained-counts');
    for (const [label, count] of [['Loaded', result.loaded], ['Matched', result.matched], ['Excluded', result.excluded],
      ['Duplicates', result.duplicates], ['Unresolved', result.unresolved]] as const) {
      const value = tag('p');
      value.append(tag('strong', String(count)), ' ' + label);
      coverage.append(value);
    }
    parent.append(coverage, tag('p', 'Received ' + result.receivedAt
      + (result.snapshotAt ? ' · Panta snapshot ' + result.snapshotAt : ' · Snapshot time unknown'), 'supporting'));
    if (result.interpretationChanged || result.queryTruncated) {
      parent.append(tag('p', result.queryTruncated ? 'Panta shortened the search.' : 'Panta interpreted the terms differently.'),
        facts([['Returned query', result.echoedQuery], ['Interpreted terms', result.interpretedTerms.join(', ') || 'Not reported']]));
    }
    if (result.hasMore) parent.append(tag('p', 'Panta reported another page. Only page 1 was requested.'));
    if (result.leads.length) parent.append(tag('h3', 'Matches'), ...result.leads.map(item => listing(item, offer)));
    if (result.unresolved) {
      parent.append(tag('h3', 'Needs verification'),
        ...result.unresolvedLeads.map(item => listing(item.lead, offer, item.reasons)));
      const missing = result.unresolved - result.unresolvedLeads.length;
      if (missing > 0) parent.append(tag('p', String(missing) + ' unresolved without enough detail to identify a listing.'));
    }
    switch (result.disposition) {
      case 'empty': return 'Panta returned no listings on page 1.';
      case 'filteredOut': return 'No listings on page 1 met the local filters.';
      case 'partial': return 'Page 1 has incomplete evidence. Review the counts and sources below.';
      case 'matches': return 'Page 1 returned ' + result.matched + (result.matched === 1 ? ' match.' : ' matches.');
    }
  }
  return { tag, parameters, identity, review, outcome };
}
