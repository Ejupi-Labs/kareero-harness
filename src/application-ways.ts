import { invoke } from '@tauri-apps/api/core';
import type { PacketOperation } from './campaign-document-packet';
import { waitForNativeResponse } from './local-goals';

export type VersionId = { goalId: string; vacancyId: string; operationId: string };
/** The saved packet a person is looking at. */
export type SavedPacket =
  | { kind: 'documents'; operation: PacketOperation }
  | { kind: 'version'; version: VersionId };

const gmailSentences = {
  ready: '',
  unverified_address: 'Kareero has not verified an address for this job.',
  no_published_address: 'This posting publishes no application email address.',
  typed_listing: 'You typed this listing in, so Kareero sends nothing for it.',
  vacancy_closed: 'The posting is closed, so Kareero will not send for it.',
  vacancy_changed: 'The posting changed since Kareero checked it, so Kareero will not send for it.',
  vacancy_check_needed: 'The last check of this posting is older than 24 hours, so it has to be checked again before Gmail can be used.',
  vacancy_unavailable: 'Kareero can no longer confirm this vacancy from its saved assessment.',
  documents_changed: 'The saved documents or the facts behind them changed, or a newer version exists.',
  unsupported_attachments: 'Gmail sending cannot take these files. It takes at most 8 PDF or Word files, 10 MB together, whose names use only plain Latin letters, digits, spaces and common signs, without a semicolon or a quotation mark.',
  documents_local: 'These documents include an edited copy which stays on this computer.',
  campaign_packet_needed: 'This vacancy comes from an official source, so Gmail needs documents saved from a search for it.',
  unreadable: 'Kareero could not read the saved job or its documents, so it cannot offer Gmail.',
};
export type GmailState = keyof typeof gmailSentences;
const usableGmail = (state: GmailState) => state === 'ready' || state === 'unverified_address';

const portalStates = ['not_paired', 'damaged', 'paired', 'documents_changed', 'not_offered', 'typed_listing'] as const;

type Sent = { goalId: string; goalTitle: string | null; confirmed: boolean };
export type Listed =
  | (Sent & { listed: 'goal_applications' | 'gmail_approvals' | 'test_portal_applications' | 'unlisted' })
  | (Sent & { listed: 'form_page'; packet: PacketOperation; filledOnly?: boolean })
  | { listed: 'imported_history' };

export type ApplicationWays = {
  gmail: { state: GmailState };
  form: { state: string };
  posting: { state: 'ready' | 'no_address'; address?: string };
  testPortal: { state: typeof portalStates[number]; attempt: 'recorded' | 'none' | 'unreadable' };
  earlier: { applications: Listed[]; complete: boolean };
};

export type WaysAdapter = {
  read(packet: SavedPacket): Promise<ApplicationWays>;
  openPosting(packet: SavedPacket): Promise<void>;
};

const object = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value);
const listedPlaces = ['goal_applications', 'gmail_approvals', 'test_portal_applications', 'form_page', 'unlisted'];
const isListed = (item: unknown) => object(item) && (item.listed === 'imported_history' ||
  (listedPlaces.includes(String(item.listed)) && typeof item.goalId === 'string' &&
    (item.goalTitle === null || typeof item.goalTitle === 'string') && typeof item.confirmed === 'boolean' &&
    (item.listed !== 'form_page' || object(item.packet))));

function isWays(value: unknown): value is ApplicationWays {
  if (!object(value)) return false;
  const { gmail, form, posting, testPortal, earlier } = value;
  return object(gmail) && Object.hasOwn(gmailSentences, String(gmail.state))
    && object(form) && typeof form.state === 'string'
    && object(posting) && (posting.state === 'ready' || posting.state === 'no_address')
    && object(testPortal) && (portalStates as readonly string[]).includes(String(testPortal.state))
    && ['recorded', 'none', 'unreadable'].includes(String(testPortal.attempt))
    && object(earlier) && typeof earlier.complete === 'boolean' && Array.isArray(earlier.applications)
    && earlier.applications.every(isListed);
}

export function createWaysAdapter(call: (command: string, args: Record<string, unknown>) => Promise<unknown> = invoke): WaysAdapter {
  return {
    async read(packet) {
      const reply = await waitForNativeResponse(call('describe_application_ways', { input: packet }), 15_000);
      if (!isWays(reply)) throw new Error('Unreadable ways to apply');
      return reply;
    },
    async openPosting(packet) {
      await waitForNativeResponse(call('open_application_posting', { input: packet }), 15_000);
    },
  };
}

/** What the screens around a packet page can open for it. */
export type PacketPageLinks = {
  /** Open the Agent session of the goal with this saved version chosen. */
  reviewWithGmail?(version: VersionId, opener: HTMLButtonElement): void;
  canOpen(listed: Listed): boolean;
  open(listed: Listed, opener: HTMLButtonElement): void;
};

const pageLinks = new WeakMap<Element, PacketPageLinks>();

/** Every packet page mounted inside `root` can reach these screens. */
export function providePacketPageLinks(root: Element, links: PacketPageLinks) {
  pageLinks.set(root, links);
}

export function packetPageLinks(from: Element) {
  for (let element: Element | null = from; element; element = element.parentElement) {
    const links = pageLinks.get(element);
    if (links) return links;
  }
  return undefined;
}

const oneRecorded = { usable: false, text: 'Kareero will not send another application for this job while one is recorded.' };

/** Why Gmail can or cannot be used for this packet. */
export function gmailNotice(ways: ApplicationWays) {
  const state = ways.gmail.state;
  if (usableGmail(state) && ways.earlier.applications.length > 0) return oneRecorded;
  return { usable: usableGmail(state), text: gmailSentences[state] };
}

export const samePacket = (listed: Listed, packet: SavedPacket) => listed.listed === 'form_page' && packet.kind === 'documents' &&
  listed.packet.packetVersionId === packet.operation.packetVersionId;

export const buttonLabels = {
  goal_applications: 'Open that goal’s applications',
  gmail_approvals: 'Open Manage Gmail approvals',
  test_portal_applications: 'Open Applications',
  form_page: 'Open that browser form',
  unlisted: null,
  imported_history: null,
} satisfies Record<Listed['listed'], string | null>;

/** Where an earlier application of the same job is listed, and the button which opens that place. */
export function earlierApplication(listed: Listed, goalId: string, packet: SavedPacket, links?: PacketPageLinks) {
  if (listed.listed === 'imported_history') {
    return { sentence: 'Your imported application history lists this job.', button: null };
  }
  const goal = listed.goalId === goalId ? 'this goal'
    : listed.goalTitle ? `your goal “${listed.goalTitle}”` : 'another goal';
  const filledOnly = listed.listed === 'form_page' && !!listed.filledOnly;
  const place = {
    goal_applications: `It is listed under Applications of ${goal}.`,
    gmail_approvals: `It is listed under Manage Gmail approvals of ${goal}.`,
    test_portal_applications: 'It is a test portal attempt, listed under Applications.',
    form_page: (samePacket(listed, packet) ? 'The browser form of these saved documents was used for it.'
      : `A browser form of ${goal}, from other saved documents, was used for it.`) +
      (filledOnly ? ' Kareero has no record of submitting it.' : ' It is listed under Today, Applications.'),
    unlisted: `Kareero keeps this job reserved for ${goal}, and no list shows the attempt.`,
  }[listed.listed];
  const button = !samePacket(listed, packet) && links?.canOpen(listed) ? buttonLabels[listed.listed] : null;
  const sent = listed.confirmed ? ' It was confirmed as sent.' : ' It is not confirmed as sent.';
  const next = listed.listed === 'form_page' && filledOnly
    ? becameOfForm(listed.packet.packetVersionId, samePacket(listed, packet), !!button, goal) : '';
  return { sentence: place + sent + next, button };
}

/** Where a form which was only filled in shows what became of it, and is stopped. */
function becameOfForm(version: string, own: boolean, button: boolean, goal: string) {
  if (own) return ' The browser form page of these saved documents shows what became of it.';
  const stopped = ', and a form which was not submitted is stopped there.';
  if (button) return ' The browser form page of those saved documents shows what became of it' + stopped;
  // A page without that button says how to reach one which has it.
  return ` It was filled in from the documents with Packet version ${version}. Their browser form page shows ` +
    `what became of it${stopped} To get there, choose Review application channels on the saved documents of ` +
    `this job in ${goal}. Where the page which opens offers ${buttonLabels.form_page}, choose it.`;
}

type Options = {
  packet: SavedPacket;
  adapter: WaysAdapter;
  goalId: string;
  links?: PacketPageLinks;
  /** The panel's own Gmail button. A page with its own button leaves this out. */
  gmail?: { label: string; open(opener: HTMLButtonElement): void };
  /** Only a saved version can go to the test portal. */
  portal?: { open(opener: HTMLButtonElement): void };
  onAnswer?(): void;
  /** The page says beside its own Gmail button why that cannot be used. */
  gmailReasonElsewhere?: boolean;
};

let panels = 0;

export function mountApplicationWays(doc: Document, options: Options) {
  const id = 'application-ways-' + ++panels;
  const element = doc.createElement('section');
  element.className = 'application-ways';
  let ways: ApplicationWays | null = null;
  let failed = false;
  let reading = 0;
  let named: Listed[] = [];
  let everRead = false;
  let disposed = false;
  let outcome = '';
  const status = doc.createElement('p');
  status.setAttribute('role', 'status');

  function text(value: string) {
    const node = doc.createElement('p');
    node.textContent = value;
    return node;
  }
  function button(label: string, key: string, click: (node: HTMLButtonElement) => void) {
    const node = doc.createElement('button');
    node.type = 'button';
    node.className = 'button button-secondary';
    node.textContent = label;
    node.dataset.way = key;
    node.onclick = () => { if (!disposed && node.isConnected && !node.disabled) click(node); };
    return node;
  }
  const heading = doc.createElement('h3');
  heading.textContent = 'Ways to apply';
  heading.tabIndex = -1;
  heading.dataset.way = 'heading';

  async function openPosting() {
    status.textContent = outcome = 'Opening the posting…';
    try {
      await options.adapter.openPosting(options.packet);
      outcome = 'The posting was opened in your browser.';
    } catch (error) {
      outcome = error === 'source_unavailable' ? 'No address of the posting is saved.'
        : 'Kareero could not open the posting in your browser.';
    }
    status.textContent = outcome;
  }

  function drawEarlier(answer: ApplicationWays) {
    const { applications, complete } = answer.earlier;
    const nodes = drawNamed(applications);
    if (!complete) {
      nodes.push(text('Kareero could not read every record, so there may be an earlier application it cannot show here.' +
        (applications.length ? '' : ' First check whether you have applied for this job already.')));
    }
    return nodes;
  }

  function drawNamed(applications: Listed[]) {
    const nodes: HTMLElement[] = [];
    if (applications.length) {
      nodes.push(text('An application for this job is already recorded.'));
      applications.forEach((listed, index) => {
        const words = earlierApplication(listed, options.goalId, options.packet, options.links);
        const line = text(words.sentence);
        line.id = `${id}-earlier-${index}`;
        nodes.push(line);
        if (words.button) {
          const open = button(words.button, 'earlier-' + index, node => options.links!.open(listed, node));
          open.setAttribute('aria-describedby', line.id);
          nodes.push(open);
        }
      });
    }
    return nodes;
  }

  /** Why Gmail cannot follow. What was named stays named while no read answers. */
  function gmail() {
    return ways ? gmailNotice(ways) : named.length ? oneRecorded : null;
  }

  function gmailReason(value: string) {
    const reason = text(value);
    reason.id = id + '-gmail';
    reason.dataset.gmailReason = '';
    return reason;
  }

  function drawPortal(answer: ApplicationWays) {
    const { state, attempt } = answer.testPortal;
    const recorded = attempt === 'recorded';
    const paired = state === 'paired';
    // Without a pairing or an attempt, no page mentions the test portal.
    if (!options.portal || !(paired || recorded || state === 'damaged' || state === 'documents_changed')) return [];
    const nodes: HTMLElement[] = [];
    if (recorded) nodes.push(text('An attempt at the test portal is recorded for this job.'));
    if (state === 'damaged') nodes.push(text('The saved pairing of the test portal on this computer cannot be read.'));
    if (state === 'documents_changed') nodes.push(text('These saved documents changed, so the test portal cannot take this version.'));
    // A recorded attempt can always be settled.
    if (recorded || (paired && !answer.earlier.applications.length)) {
      nodes.push(button('Review application at test portal', 'portal', node => options.portal!.open(node)));
    }
    return nodes;
  }

  function draw() {
    const held = doc.activeElement instanceof HTMLElement && element.contains(doc.activeElement)
      ? doc.activeElement.dataset.way : undefined;
    const nodes: HTMLElement[] = [heading];
    if (!ways) {
      nodes.push(...drawNamed(named));
      if (named.length && !options.gmailReasonElsewhere) nodes.push(gmailReason(oneRecorded.text));
      if (failed) {
        nodes.push(text('Kareero could not read the ways to apply for this job.' +
          (everRead ? '' : ' First check whether you have applied for this job already.')),
        button('Read the ways again', 'again', () => { void refresh(); }));
      } else nodes.push(text('Reading the ways to apply…'));
    } else {
      nodes.push(...drawEarlier(ways));
      const notice = gmailNotice(ways);
      const reason = notice.text && !options.gmailReasonElsewhere ? gmailReason(notice.text) : null;
      if (reason) nodes.push(reason);
      if (options.gmail) {
        const open = button(options.gmail.label, 'gmail', node => options.gmail!.open(node));
        open.disabled = !notice.usable;
        if (reason) open.setAttribute('aria-describedby', reason.id);
        nodes.push(open);
      }
      nodes.push(ways.posting.state === 'ready'
        ? button('Open the posting', 'posting', () => { void openPosting(); })
        : text('No address of the posting is saved.'));
      nodes.push(...drawPortal(ways));
    }
    status.textContent = outcome;
    element.replaceChildren(...nodes, status);
    if (held) (element.querySelector<HTMLElement>(`[data-way="${held}"]:not(:disabled)`) ?? heading).focus();
  }

  async function refresh() {
    const current = ++reading;
    failed = false;
    if (!ways) draw();
    let answer: ApplicationWays | null = null;
    try { answer = await options.adapter.read(options.packet); }
    catch { /* The page says that the ways could not be read. */ }
    if (disposed || current !== reading) return;
    // A read which cannot see every record takes back nothing which was named.
    if (answer && !answer.earlier.complete && !answer.earlier.applications.length) {
      answer = { ...answer, earlier: { complete: false, applications: named } };
    }
    if (answer) {
      named = answer.earlier.applications;
      everRead = true;
    }
    ways = answer;
    failed = !answer;
    draw();
    options.onAnswer?.();
  }

  void refresh();
  return {
    element,
    answer: () => ways,
    failed: () => failed,
    gmail,
    /** The stopped form of these documents no longer keeps the job. */
    formReleased() { named = named.filter(listed => !samePacket(listed, options.packet)); },
    refresh,
    /** Say below the ways what became of a button pressed among them. */
    say(message: string) { status.textContent = outcome = message; },
    dispose() { disposed = true; },
  };
}
export type ApplicationWaysPanel = ReturnType<typeof mountApplicationWays>;
