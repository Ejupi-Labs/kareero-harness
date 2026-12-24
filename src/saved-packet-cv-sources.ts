import type { ConfirmedPacketCv } from './native-saved-campaign-packet-cv';
import { revealSavedCvControl } from './saved-cv-receipt-view';
import { savedTime } from './saved-opportunities';
import { focusWithoutMovingReadingPosition } from './workspace-focus';

/** Render only the selected evidence in the already verified original review. */
export function presentPacketCvSources(doc: Document, original: ConfirmedPacketCv, id: string, back: HTMLButtonElement) {
  const { draft, document: file } = original.review;
  const { language, narrative } = draft.request;
  const element = <K extends keyof HTMLElementTagNameMap>(tag: K, value?: string) => {
    const node = doc.createElement(tag);
    if (value !== undefined) node.textContent = value;
    return node;
  };
  const panel = element('section');
  panel.className = 'packet-cv-sources';
  panel.dataset.packetCvSources = '';
  panel.id = id;
  const heading = element('h4', 'Sources for the saved CV');
  heading.id = id + '-heading';
  heading.tabIndex = -1;
  panel.setAttribute('aria-labelledby', heading.id);
  const title = element('p', draft.source.listingTitle);
  title.dir = 'auto'; title.lang = language;
  const facts = element('dl');
  facts.className = 'vacancy-facts';
  function fact(label: string, value: string) {
    const detail = element('dd', value);
    detail.dir = 'auto';
    facts.append(element('dt', label), detail);
  }
  fact('Language', language);
  fact('Original Word file', `${file.filename} · Version ${file.fileVersionId}`);
  const count = draft.facts.length;
  const counts = element('p', [`${count} confirmed ${count === 1 ? 'experience' : 'experiences'}`,
    ...(narrative ? ['1 selected narrative'] : [])].join(' · '));
  panel.append(heading, title, facts, counts, back);

  const navigation = element('nav'), links = element('ul'), entries = element('div');
  navigation.setAttribute('aria-label', 'Jump to a source');
  navigation.append(links);
  panel.append(navigation, entries);
  function entry(name: string, position: string, contribution: string, reference: string, type?: string,
    confirmedAt?: string) {
    const section = element('section');
    const title = element('h5', name);
    title.id = id + '-' + position;
    title.tabIndex = -1; title.dir = 'auto';
    section.setAttribute('aria-labelledby', title.id);
    section.append(title);
    if (type && confirmedAt) {
      const confirmed = element('p');
      const date = element('time', savedTime(confirmedAt));
      date.dateTime = confirmedAt;
      confirmed.append(type + ' · Confirmed ', date);
      section.append(confirmed);
    }
    const words = element('p', contribution);
    words.dataset.packetCvSourceText = '';
    words.dir = 'auto'; words.lang = language;
    section.append(words);
    const supporting = element('details');
    supporting.append(element('summary', 'Source reference'), element('p', reference));
    section.append(supporting);
    entries.append(section);
    const item = element('li'), jump = element('a', name);
    jump.href = '#' + title.id;
    jump.dir = 'auto';
    jump.dataset.packetCvAction = 'source-entry';
    jump.onclick = event => {
      if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
      event.preventDefault();
      focusWithoutMovingReadingPosition(title);
      revealSavedCvControl(title);
    };
    item.append(jump); links.append(item);
  }
  if (narrative) entry('Selected narrative', 'narrative', narrative.excerpt,
    `Version ${narrative.fileVersionId} · SHA-256 ${narrative.contentDigest}`);
  const occurrences = new Map<string, number>();
  for (const experience of draft.facts) occurrences.set(experience.source, (occurrences.get(experience.source) ?? 0) + 1);
  for (const [index, experience] of draft.facts.entries()) {
    const position = index + 1;
    const name = occurrences.get(experience.source) === 1 ? experience.source : `${experience.source} · Experience ${position}`;
    entry(name, 'experience-' + position, experience.contribution,
      `Fact ${experience.id} · Revision ${experience.revision}`, experience.kind === 'employment' ? 'Employment' : 'Project',
      experience.confirmedAt);
  }
  return { panel, heading };
}
