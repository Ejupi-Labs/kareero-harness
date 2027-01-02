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
const jobs = ['current', 'changed', 'unreadable', 'model_unavailable'] as const;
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
  jobChanged: 'The posting, its assessment or a fact it uses has changed since this packet was reviewed. For a new application, prepare the files again from a current assessment of the job.',
  modelUnavailable: 'The connection to the AI model which assessed this job has changed or cannot be read, so Kareero cannot say whether these files are still current. Check your connections in Settings, then assess the job again. If you removed or replaced that connection, assessing it again needs a new campaign which uses the new model.',
  jobUnreadable: 'Kareero could not read the saved job, so it cannot say whether these files are still current.',
  prepareAgain: 'To put your current details on a document, prepare it again and review a packet with the new file.',
  noneSaved: 'You have no saved contact details now, so a document which you prepare again carries none.',
  savedDraft: 'A CV from a saved CV draft takes new contact details there. Open the saved CV draft, choose Use my new contact details if it is offered, save the CV file and review a packet with it.',
  savedDraftFromPacket: 'A CV from a saved CV draft takes new contact details there. Choose Prepare a document from confirmed facts, open the saved CV draft, choose Use my new contact details if it is offered, save the CV file and review a packet with it.',
  readAgain: 'Kareero read these files again.',
  addInProfile: 'You can add them in Career profile, under Name and contact details.',
};

export type PacketFileDescription = {
  fileVersionId: string; filename: string; role: PacketMember['role']; kind?: typeof kinds[number];
  notAdded: (keyof typeof missing)[]; detailsChanged: boolean; savedDraft: boolean; reason?: keyof typeof reasons; words: string[];
};
export type PacketDescription = {
  job: typeof jobs[number]; detailsUnreadable: boolean; savedNotAdded: (keyof typeof missing)[]; files: PacketFileDescription[];
};

const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);

/** Files which a packet cannot take at all, so nothing is advised about their details. */
const cannotJoin: PacketFileDescription['reason'][] = ['personal_letter', 'two_column_cv', 'edited_cv_for_this_job'];
const isMissing = (value: unknown) => Array.isArray(value) && value.every(item => Object.hasOwn(missing, String(item)));

/** Only an answer about exactly these files is an answer. */
export function describesPacket(value: unknown, members: PacketMember[]): value is PacketDescription {
  if (!object(value) || !jobs.includes(value.job as PacketDescription['job']) ||
      typeof value.detailsUnreadable !== 'boolean' || !isMissing(value.savedNotAdded) ||
      !Array.isArray(value.files) || value.files.length !== members.length) return false;
  return value.files.every((file, index) => object(file) && file.fileVersionId === members[index].fileVersionId &&
    file.filename === members[index].filename && file.role === members[index].role &&
    (file.kind === undefined ? file.reason === 'unreadable' || file.reason === 'later_version' : kinds.includes(file.kind as typeof kinds[number])) &&
    isMissing(file.notAdded) && typeof file.savedDraft === 'boolean' &&
    typeof file.detailsChanged === 'boolean' && (file.reason === undefined || Object.hasOwn(reasons, String(file.reason))) &&
    Array.isArray(file.words) && file.words.every(words => typeof words === 'string'));
}

type Options = {
  members: PacketMember[];
  read(): Promise<unknown>;
  contact?: ContactAccess;
  /** The page offers Prepare a document from confirmed facts. */
  prepare?: boolean;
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
  /** These words held the focus or were asked for, so they never become empty. */
  let attended = false;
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
      attended = true;
      returnedWords = said ?? '';
      draw();
      summary.focus();
      void refresh();
    });
  }
  function again() {
    attended = true;
    answer = 'reading';
    draw();
    void refresh();
  }

  function summaryNodes() {
    const nodes: HTMLElement[] = returnedWords ? [line(returnedWords)] : [];
    const retry = () => button('Check these files again', 'files-again', again);
    if (answer === 'reading') return [...nodes, line(packetFileWords.reading)];
    if (answer === 'failed') return [...nodes, line(packetFileWords.failed), retry()];
    const { job, detailsUnreadable, savedNotAdded, files: described } = answer;
    if (job === 'changed') nodes.push(line(packetFileWords.jobChanged));
    if (job === 'unreadable') nodes.push(line(packetFileWords.jobUnreadable));
    if (job === 'model_unavailable') nodes.push(line(packetFileWords.modelUnavailable));
    const noneSaved = savedNotAdded.includes('details');
    const changed = described.filter(file => file.detailsChanged && !cannotJoin.includes(file.reason));
    if (changed.some(file => !file.savedDraft)) {
      nodes.push(line(noneSaved ? packetFileWords.noneSaved : packetFileWords.prepareAgain));
    }
    if (changed.some(file => file.savedDraft)) {
      nodes.push(line(options.prepare ? packetFileWords.savedDraftFromPacket : packetFileWords.savedDraft));
    }
    if (detailsUnreadable) {
      nodes.push(line(detailsUnreadableWords));
      if (options.contact?.open) nodes.push(button('Open Career profile', 'files-profile', addDetails));
    } else if (noneSaved && changed.length ||
        described.some(file => file.notAdded.length && (!file.detailsChanged || savedNotAdded.length))) {
      // Preparing alone cannot add what the saved details do not hold.
      nodes.push(options.contact?.open ? button('Add contact details', 'files-add', addDetails)
        : line(packetFileWords.addInProfile));
    }
    if (job === 'unreadable' || job === 'model_unavailable' || described.some(file => file.reason === 'unreadable')) nodes.push(retry());
    return nodes;
  }

  function draw() {
    if (disposed) return;
    const active = doc.activeElement;
    const held = active instanceof HTMLElement && summary.contains(active) ? active.dataset.packetFocus : undefined;
    files.forEach((node, index) => {
      node.replaceChildren(...typeof answer === 'object' ? fileNodes(answer.files[index], index) : []);
    });
    if (held) attended = true;
    const below = summaryNodes();
    // Never leave the focus on words which say nothing.
    if (!below.length && attended) below.push(line(packetFileWords.readAgain));
    summary.replaceChildren(...below);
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
