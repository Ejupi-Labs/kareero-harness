import { validGoalReceipt, type PacketReceipt } from './campaign-document-packet';
import { watchPacketReading } from './campaign-packet-reading';
import { captureDocumentScroll } from './document-recovery-feedback';
import type { SavedApplicationPackets } from './native-saved-application-packets';
import { exactSavedPacketValue } from './native-saved-campaign-packet-cv';
import { mountSavedPacketCvReader, watchSavedPacketCvPress } from './saved-campaign-packet-cv';
import { focusWithoutMovingReadingPosition, focusWorkspaceControl, restoringReadingPosition, revealWorkspaceControl } from './workspace-focus';

const roles = { cv: 'CV', cover_letter: 'Cover letter', other: 'Other document' };
const deadline = 10_000;

export function mountSavedApplicationPackets(host: HTMLElement, goalId: string, service: SavedApplicationPackets,
  back: () => void): { dispose(): void } {
  const doc = host.ownerDocument;
  const seen = new Set<string>();
  const lifetime = new AbortController();
  const press = watchSavedPacketCvPress(host);
  let reader: ReturnType<typeof mountSavedPacketCvReader> | undefined;
  const reading = watchPacketReading(host, press.continues, event => !!reader?.repeatsRead(event));
  let detail: HTMLElement | undefined;
  let before: string | null = null;
  let pending: { timer?: ReturnType<typeof setTimeout> } | undefined;

  function element<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string) {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    return node;
  }
  function section() {
    const panel = element('section');
    panel.className = 'saved-application-packets';
    return panel;
  }
  function live(node: HTMLElement) {
    return !lifetime.signal.aborted && host.contains(node) && node.isConnected &&
      !node.closest('[hidden], [inert], [aria-hidden=true]');
  }
  function button(label: string, action: () => void) {
    const node = element('button', label);
    node.type = 'button';
    node.className = 'button button-secondary';
    node.onkeydown = event => {
      if ((event.repeat || event.isComposing) && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
    };
    node.onclick = event => {
      if (event.defaultPrevented || event.detail > 1 || event.button !== 0 || doc.hidden || !live(node) ||
          node.disabled || node.getAttribute('aria-disabled') === 'true') return;
      action();
    };
    return node;
  }
  // A reply must not move focus after the user has started reading elsewhere.
  function retireTrigger(control: HTMLButtonElement, next: HTMLElement, follow: boolean) {
    if (follow && doc.activeElement === control) focusWorkspaceControl(next);
    if (doc.activeElement !== control) {
      control.hidden = true;
      return;
    }
    control.setAttribute('aria-disabled', 'true');
    control.addEventListener('blur', () => { control.hidden = true; }, { once: true });
  }
  function identify(packet: PacketReceipt, label: 'h1' | 'h2') {
    const { source, campaignId } = packet.binding;
    const { authority, tenant, postingId } = source.officialSource;
    const group = element('div');
    group.className = 'packet-history-identity';
    const title = element(label, source.listingTitle);
    title.dir = 'auto';
    const origin = element('p', campaignId ? 'Campaign' : 'Panta');
    for (const [name, value] of [['Source', authority], ['Tenant', tenant], ['Posting', postingId]]) {
      origin.append(' · ' + name + ' ', element('bdi', value));
    }
    group.append(title, origin, element('p', 'Packet version ' + packet.operation.packetVersionId));
    return { group, title };
  }

  const list = section(), heading = element('h1', 'Saved application packets');
  const status = element('p'), rows = element('ul');
  const exit = button('Back to document review history', () => { dispose(); back(); });
  const more = button('Show older packets', () => loadPage(more));
  heading.tabIndex = status.tabIndex = -1;
  status.setAttribute('role', 'status');
  rows.className = 'packet-history-list';
  more.hidden = true;
  list.append(heading, exit, element('p', 'These packets were saved on this device for this goal. Saving a packet does not submit an application.'),
    rows, status, more);
  host.replaceChildren(list);
  host.addEventListener('focusin', event => {
    const control = event.target;
    if (!(control instanceof HTMLButtonElement) || restoringReadingPosition(control) || reading.isReading()) return;
    if (control.matches('[data-view-packet], [data-packet-focus]') && control.matches(':focus-visible')) {
      const context = control.closest<HTMLElement>('[data-focus-context]');
      revealWorkspaceControl(control, context);
      if (context && context.getBoundingClientRect().height + 20 > (doc.defaultView?.innerHeight ?? 0)) {
        revealWorkspaceControl(control, context.querySelector('[data-focus-identity]'));
      }
    }
  }, { signal: lifetime.signal });

  function cancel() {
    clearTimeout(pending?.timer);
    pending = undefined;
  }
  // Retire one request exactly once, including while its selected message is still being read.
  function request<T>(owner: HTMLElement, read: () => Promise<T | null>, publish: (result: T | null) => void) {
    const ticket: NonNullable<typeof pending> = {};
    pending = ticket;
    let settled = false;
    function finish(result: T | null) {
      if (settled || ticket !== pending) return;
      settled = true;
      clearTimeout(ticket.timer);
      function commit() {
        if (ticket !== pending || !live(owner)) return;
        pending = undefined;
        publish(result);
      }
      if (!reading.defer(commit)) commit();
    }
    ticket.timer = setTimeout(() => finish(null), deadline);
    try { void read().then(finish, () => finish(null)); }
    catch { finish(null); }
  }

  function row(packet: PacketReceipt) {
    const item = element('li');
    const { group } = identify(packet, 'h2');
    item.dataset.focusContext = '';
    group.id = 'packet-history-' + packet.operation.packetVersionId;
    group.lastElementChild!.setAttribute('data-focus-identity', '');
    const view = button('View packet', () => {
      if (!pending && !detail && !reading.isReading()) openPacket(packet, view);
    });
    view.dataset.viewPacket = '';
    view.setAttribute('aria-describedby', group.id);
    item.append(group, view);
    return item;
  }

  function loadPage(trigger?: HTMLButtonElement) {
    if (pending || !live(list) || reading.isReading()) return;
    const boundary = before;
    more.setAttribute('aria-disabled', 'true');
    status.textContent = boundary ? 'Loading older packets…' : 'Loading saved packets…';
    const existing = rows.querySelectorAll('button');
    for (const action of existing) action.setAttribute('aria-disabled', 'true');
    // The shorter loading message can clamp the scroll position at the bottom of the page.
    const owns = trigger && reading.checkpoint();
    request(list, async () => {
      const result = await service.list(boundary, new Set(seen));
      if (!result) return null;
      const { packets, versions, nextBefore } = structuredClone(result);
      if (versions.length > 50 || new Set(versions).size !== versions.length || versions.some(id => seen.has(id)) ||
          (nextBefore !== null && (versions.length !== 50 || nextBefore !== versions.at(-1)))) return null;
      let index = -1;
      for (const packet of packets) {
        if (packet.state !== 'saved' || !validGoalReceipt(packet, goalId)) return null;
        index = versions.indexOf(packet.operation.packetVersionId, index + 1);
        if (index < 0) return null;
      }
      return { versions, nextBefore, items: packets.map(row) };
    }, result => {
      for (const action of existing) action.removeAttribute('aria-disabled');
      more.removeAttribute('aria-disabled');
      if (!result) {
        status.textContent = 'Could not confirm this page of saved packets.';
        more.textContent = 'Try again';
        more.hidden = false;
        return;
      }
      const { versions, nextBefore, items } = result;
      const follow = owns?.() && doc.activeElement === more;
      for (const id of versions) seen.add(id);
      before = nextBefore;
      rows.append(...items);
      status.textContent = items.length
        ? `${items.length} saved ${items.length === 1 ? 'packet' : 'packets'} added.`
        : versions.length ? 'This page contains only reviews. No packets were saved on this page.'
          : rows.childElementCount ? 'No more saved packets.' : 'No saved packets for this goal.';
      const first = items[0]?.querySelector('button');
      if (!before) retireTrigger(more, first ?? status, !!follow);
      else {
        more.textContent = 'Show older packets';
        more.hidden = false;
        if (follow && first) focusWorkspaceControl(first, items[0]);
      }
    });
  }

  function openPacket(snapshot: PacketReceipt, opener: HTMLButtonElement) {
    const position = captureDocumentScroll(doc);
    const panel = section();
    detail = panel;
    const { group, title } = identify(snapshot, 'h1');
    const message = element('p'), documents = element('ol');
    documents.className = 'packet-history-files';
    message.setAttribute('role', 'status');
    const retry = button('Try again', check);
    const leave = button('Back to saved packets', () => {
      cancel();
      reader?.dispose();
      reader = undefined;
      panel.remove();
      detail = undefined;
      list.hidden = false;
      focusWithoutMovingReadingPosition(opener);
      position.restore();
    });
    function check() {
      if (pending || detail !== panel || !live(panel) || reading.isReading()) return;
      const owns = reading.checkpoint();
      retry.setAttribute('aria-disabled', 'true');
      message.textContent = 'Checking this saved packet…';
      request(panel, async () => {
        const observed = await service.check(structuredClone(snapshot));
        return observed && exactSavedPacketValue(observed, snapshot) ? snapshot : null;
      }, packet => {
        if (!packet) {
          message.textContent = 'Could not confirm this saved packet. No files are shown.';
          retry.hidden = false;
          retry.removeAttribute('aria-disabled');
          return;
        }
        const { members } = packet.binding;
        message.textContent = members.length === 1 ? '1 saved document' : `${members.length} saved documents`;
        const digest = element('p', 'Packet review SHA-256 ' + packet.operation.reviewDigest);
        documents.before(digest);
        members.forEach((member, index) => {
          const slot = element('li');
          slot.dataset.focusContext = '';
          const label = element('h2', roles[member.role]);
          const filename = element('p', member.filename);
          filename.dir = 'auto';
          filename.id = 'packet-document-' + member.fileVersionId;
          const version = element('p', 'File version ' + member.fileVersionId);
          version.id = filename.id + '-version';
          version.dataset.focusIdentity = '';
          slot.append(label, filename, version, element('p', 'SHA-256 ' + member.contentDigest));
          if (packet.binding.campaignId && member.role === 'cv') {
            const read = button('Read saved CV', () => openReader(packet, index, panel, slot, read));
            read.dataset.packetFocus = 'read-cv-' + index;
            read.setAttribute('aria-describedby', filename.id + ' ' + version.id);
            read.setAttribute('aria-expanded', 'false');
            slot.append(read);
          }
          documents.append(slot);
        });
        retireTrigger(retry, message, owns());
      });
    }
    title.tabIndex = message.tabIndex = -1;
    retry.hidden = true;
    panel.append(title, group, leave, message, retry, documents);
    list.hidden = true;
    host.append(panel);
    focusWorkspaceControl(title);
    check();
  }

  function openReader(packet: PacketReceipt, memberIndex: number, panel: HTMLElement, slot: HTMLElement, opener: HTMLButtonElement) {
    const { campaignId, selection } = packet.binding;
    if (!campaignId || reading.isReading() || detail !== panel) return;
    if (reader?.opener === opener) { reader.startRead(); return; }
    reader?.dispose();
    const reference = { packet: structuredClone(packet), memberIndex, entry: { goalId, campaignId, vacancyId: selection.vacancyId } };
    const current = () => detail === panel && live(opener) && opener.parentElement === slot && panel.contains(slot) &&
      reader?.reference === reference && exactSavedPacketValue(reference.packet, packet);
    // Pass only the two historical operations, even if a wider service was supplied.
    const mounted = mountSavedPacketCvReader({
      slot, opener, reference, surface: panel, current, receiptCurrent: () => false,
      service: { read: ref => service.cv.read(ref), compare: original => service.cv.compare(original) },
      checkpoint: reading.checkpoint, continues: press.continues,
      onBack() {
        if (reader !== mounted || !current()) return;
        reader = undefined;
        mounted.dispose();
        mounted.focusBack();
      },
    });
    reader = mounted;
    mounted.startRead();
  }

  function dispose() {
    if (lifetime.signal.aborted) return;
    lifetime.abort();
    cancel();
    reader?.dispose();
    reader = undefined;
    reading.dispose();
    press.dispose();
    detail?.remove();
    list.remove();
  }
  focusWorkspaceControl(heading);
  loadPage();
  return { dispose };
}
