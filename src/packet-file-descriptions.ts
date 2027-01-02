/**
 * What Kareero says about each file of a packet, and once below the files what
 * the person can do. It only explains: saving, approval and sending keep their
 * own checks.
 */
import {
  detailsChangedWords, detailsUnreadableWords, noDetailsWords, noNameWords, noReachWords, type ContactAccess,
} from './document-contact-notices';
import { laterVersionWords } from './document-lines';
import { personalLetterNotice } from './personal-letter-delivery';
import type { PacketMember } from './campaign-document-packet';

const kinds = ['imported', 'cv', 'cover_letter', 'edited_cv', 'edited_letter', 'personal_letter', 'two_column_cv'] as const;
const missing = { details: noDetailsWords, name: noNameWords, email_or_phone: noReachWords };
const jobs = ['current', 'changed', 'unreadable'] as const;
const reasons = {
  unreadable: 'Kareero could not read the record of this file. Try again.',
  later_version: laterVersionWords,
  personal_letter: personalLetterNotice,
  two_column_cv: 'Kareero cannot use a two-column CV in a packet yet. Choose another CV.',
  other_job: 'This file was prepared for another job.',
  wrong_use: '',
  changed_bytes: 'The saved file no longer matches the copy you reviewed. Choose another file.',
  unfinished_save: 'The save of this file was not finished. Finish that save before you use this file.',
  fact_changed: 'A fact in this file has changed in your career profile. Prepare the file again.',
  earlier_assessment: 'This file was prepared before the job was assessed again. Prepare the file again.',
  edited_letter: 'This letter holds words you changed. Kareero cannot use it in a packet yet. Choose the original letter.',
  edited_cv_for_this_job: 'This CV holds changes to its wording or sections. Kareero cannot use it for this job yet. Choose the original CV.',
};
const importedWords = 'Kareero does not check what this file contains.';
const ownWords = 'This file holds words you wrote. Kareero has not checked them against your confirmed facts. Read them before you continue.';
export const packetFileWords = {
  reading: 'Reading what these files hold…',
  failed: 'Kareero could not read what these files hold.',
  jobChanged: 'The posting, its assessment or a fact it uses has changed. Assess the job again, then prepare the files again.',
  jobUnreadable: 'Kareero could not read the saved job, so it cannot say whether these files are still current.',
  prepareAgain: 'To put your current details on a document, prepare it again and review a packet with the new file.',
  savedDraft: 'An edited CV takes them in its saved draft, with Use my new contact details.',
  addInProfile: 'You can add them in Career profile, under Name and contact details.',
};

export type PacketFileDescription = {
  fileVersionId: string; filename: string; role: PacketMember['role']; kind?: typeof kinds[number];
  notAdded: (keyof typeof missing)[]; detailsChanged: boolean; reason?: keyof typeof reasons; words: string[];
};
export type PacketDescription = { job: typeof jobs[number]; detailsUnreadable: boolean; files: PacketFileDescription[] };

const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);

/** Only an answer about exactly these files is an answer. */
export function describesPacket(value: unknown, members: PacketMember[]): value is PacketDescription {
  if (!object(value) || !jobs.includes(value.job as PacketDescription['job']) ||
      typeof value.detailsUnreadable !== 'boolean' || !Array.isArray(value.files) || value.files.length !== members.length) return false;
  return value.files.every((file, index) => object(file) && file.fileVersionId === members[index].fileVersionId &&
    file.filename === members[index].filename && file.role === members[index].role &&
    (file.kind === undefined ? file.reason === 'unreadable' || file.reason === 'later_version' : kinds.includes(file.kind as typeof kinds[number])) &&
    Array.isArray(file.notAdded) && file.notAdded.every(item => Object.hasOwn(missing, String(item))) &&
    typeof file.detailsChanged === 'boolean' && (file.reason === undefined || Object.hasOwn(reasons, String(file.reason))) &&
    Array.isArray(file.words) && file.words.every(words => typeof words === 'string'));
}

type Options = {
  members: PacketMember[];
  read(): Promise<unknown>;
  contact?: ContactAccess;
};

export function mountPacketFileDescriptions(doc: Document, options: Options) {
  const members = structuredClone(options.members);
  const files = members.map(() => {
    const node = doc.createElement('div');
    node.className = 'packet-file-description';
    return node;
  });
  const summary = doc.createElement('div');
  summary.className = 'packet-file-summary';
  summary.tabIndex = -1;
  summary.dataset.packetFocus = 'files-summary';
  /** Members beside which the page already says that a personal letter cannot be sent. */
  const noticed = new Set<number>();
  let answer: PacketDescription | 'reading' | 'failed' = 'reading';
  let returnedWords = '';
  let ticket = 0;
  let disposed = false;

  function line(words: string) {
    const node = doc.createElement('p');
    node.textContent = words;
    return node;
  }
  function button(label: string, key: string, action: () => void) {
    const node = doc.createElement('button');
    node.type = 'button';
    node.className = 'button button-secondary';
    node.textContent = label;
    node.dataset.packetFocus = key;
    node.onclick = () => { if (!disposed && node.isConnected && !node.closest('[hidden], [inert]')) action(); };
    return node;
  }

  function fileNodes(file: PacketFileDescription, index: number) {
    const nodes: HTMLElement[] = [];
    if (file.reason && !(file.reason === 'personal_letter' && noticed.has(index))) {
      nodes.push(line(file.reason !== 'wrong_use' ? reasons[file.reason]
        : ['cover_letter', 'edited_letter', 'personal_letter'].includes(file.kind ?? '')
          ? 'This file is a cover letter. Choose Cover letter.' : 'This file is a CV. Choose CV.'));
    }
    if (file.kind === 'imported') nodes.push(line(importedWords));
    nodes.push(...file.notAdded.map(item => line(missing[item])));
    if (file.detailsChanged) nodes.push(line(detailsChangedWords));
    if (file.words.length) {
      const list = doc.createElement('ul');
      for (const words of file.words) {
        const item = doc.createElement('li');
        item.dir = 'auto';
        item.textContent = words;
        list.append(item);
      }
      nodes.push(line(ownWords), list);
    }
    return nodes;
  }

  function addDetails() {
    options.contact?.open?.(said => {
      if (disposed) return;
      returnedWords = said ?? '';
      draw();
      summary.focus();
      void refresh();
    });
  }
  function again() {
    answer = 'reading';
    draw();
    void refresh();
  }

  function summaryNodes() {
    const nodes: HTMLElement[] = returnedWords ? [line(returnedWords)] : [];
    const retry = () => button('Check these files again', 'files-again', again);
    if (answer === 'reading') return [...nodes, line(packetFileWords.reading)];
    if (answer === 'failed') return [...nodes, line(packetFileWords.failed), retry()];
    const { job, detailsUnreadable, files: described } = answer;
    if (job === 'changed') nodes.push(line(packetFileWords.jobChanged));
    if (job === 'unreadable') nodes.push(line(packetFileWords.jobUnreadable));
    const inSavedDraft = (file: PacketFileDescription) => file.kind === 'edited_cv' || file.kind === 'two_column_cv';
    const changed = described.filter(file => file.detailsChanged);
    if (changed.some(file => !inSavedDraft(file))) nodes.push(line(packetFileWords.prepareAgain));
    if (changed.some(inSavedDraft)) nodes.push(line(packetFileWords.savedDraft));
    if (detailsUnreadable) {
      nodes.push(line(detailsUnreadableWords));
      if (options.contact?.open) nodes.push(button('Open Career profile', 'files-profile', addDetails));
    } else if (described.some(file => file.notAdded.length && !file.detailsChanged)) {
      // Unchanged details do not hold what the document lacks either.
      nodes.push(options.contact?.open ? button('Add contact details', 'files-add', addDetails)
        : line(packetFileWords.addInProfile));
    }
    if (job === 'unreadable' || described.some(file => file.reason === 'unreadable')) nodes.push(retry());
    return nodes;
  }

  function draw() {
    if (disposed) return;
    const active = doc.activeElement;
    const held = active instanceof HTMLElement && summary.contains(active) ? active.dataset.packetFocus : undefined;
    files.forEach((node, index) => {
      node.replaceChildren(...typeof answer === 'object' ? fileNodes(answer.files[index], index) : []);
    });
    summary.replaceChildren(...summaryNodes());
    summary.hidden = !summary.childElementCount;
    if (held) (summary.querySelector<HTMLElement>(`[data-packet-focus="${held}"]`) ?? summary).focus();
  }

  async function refresh() {
    const current = ++ticket;
    let next: PacketDescription | 'failed' = 'failed';
    try {
      const reply = await options.read();
      if (describesPacket(reply, members)) next = reply;
    } catch { /* The page says that the files could not be read. */ }
    if (disposed || current !== ticket) return;
    // Redraw only for another answer, so that a selection stays.
    if (JSON.stringify(next) === JSON.stringify(answer)) return;
    answer = next;
    draw();
  }

  const unwatch = options.contact?.watch?.(() => {
    // After a save, words about typed details which were dropped are no longer true.
    if (returnedWords) { returnedWords = ''; draw(); }
    void refresh();
  });
  draw();
  void refresh();
  return {
    summary,
    /** What is said under the member at this position. */
    file(index: number, personalLetterNoticed: boolean) {
      if (personalLetterNoticed !== noticed.has(index)) {
        if (personalLetterNoticed) noticed.add(index); else noticed.delete(index);
        draw();
      }
      return files[index];
    },
    refresh,
    /** Draws the words anew for a page which is redrawn around them. */
    draw,
    dispose() { disposed = true; ticket++; unwatch?.(); },
  };
}
export type PacketFileDescriptionsPanel = ReturnType<typeof mountPacketFileDescriptions>;
