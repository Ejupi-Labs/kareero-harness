"""Navigate the unchanged renderer using the isolated window's real input."""

import json


HELPERS = """
const app = document.querySelector('#app');
const structural = e => !!e && e.isConnected && app?.contains(e)
  && !e.closest('[hidden], [inert], [aria-hidden="true"]');
const shown = e => structural(e) && getComputedStyle(e).visibility === 'visible'
  && getComputedStyle(e).display !== 'none' && e.getClientRects().length > 0;
const matches = (selector, text, root = app) => [...(root?.querySelectorAll(selector) || [])].filter(e => shown(e)
    && (text === null || e.textContent.trim() === text));
const one = (selector, text, root = app) => {
  const values = matches(selector, text, root);
  return values.length === 1 ? values[0] : null;
};
const ready = e => shown(e) && !e.disabled && e.getAttribute('aria-disabled') !== 'true';
const focused = e => shown(e) && document.hasFocus() && document.activeElement === e;
const inView = e => {
  if (!shown(e)) return false;
  const r = e.getBoundingClientRect();
  return r.width > 0 && r.height > 0 && r.left >= 0 && r.top >= 0
    && r.right <= innerWidth && r.bottom <= innerHeight;
};
const unobscured = e => {
  if (!inView(e)) return false;
  const r = e.getBoundingClientRect();
  return e.contains(document.elementFromPoint((r.left + r.right) / 2, (r.top + r.bottom) / 2));
};
const identify = e => e ? window.choiceNodes(e) : null;
const geometry = e => {
  const box = e.getBoundingClientRect();
  return [box.left, box.top, box.right, box.bottom];
};
const viewport = () => [innerWidth, innerHeight, scrollX, scrollY];
const edge = e => !inView(e) ? 'settle-hidden-edge' : !unobscured(e) ? 'settle-obscured-center' : 'ready';
const controlEdge = e => {
  const box = e.getBoundingClientRect();
  const root = document.scrollingElement;
  if (root && (root.scrollWidth > innerWidth || scrollX !== 0)) return 'settle-page-overflow';
  if (!(box.width > 0 && box.height > 0)) return 'settle-hidden-edge';
  if (box.left < 0 || box.right > innerWidth) return 'settle-horizontal-edge';
  if (box.top < 0 && box.bottom > innerHeight) return 'settle-vertical-edges';
  if (box.top < 0) return 'settle-top-edge';
  if (box.bottom > innerHeight) return 'settle-bottom-edge';
  return unobscured(e) ? 'ready' : 'settle-obscured-center';
};
const active = document.activeElement;
const ownedFocus = document.hasFocus() && (active === document.body || shown(active));
const selectionProof = () => {
  const selection = document.getSelection();
  if (!selection || !selection.isCollapsed) return null;
  const anchor = identify(selection.anchorNode), focus = identify(selection.focusNode);
  if ((selection.anchorNode && anchor === null) || (selection.focusNode && focus === null)) return null;
  return [anchor, selection.anchorOffset, focus, selection.focusOffset];
};
const peer = window.wordVisit.inspect();
"""


def expression(condition):
    return '(() => {' + HELPERS + 'return (' + condition + ');})()'


def node(selector, title=None, root=None):
    value = f'one({json.dumps(selector)}, {json.dumps(title)}'
    return value + (', ' + root if root else '') + ')'


def exact(selector, title, root=None):
    return f'!!{node(selector, title, root)}'


def absent(selector, title, root=None):
    value = f'matches({json.dumps(selector)}, {json.dumps(title)}'
    return value + (', ' + root if root else '') + ').length === 0'


def both(*conditions):
    return ' && '.join(f'({condition})' for condition in conditions)


def wait(ui, condition, label):
    ui.wait(expression(both('!peer.failed', condition)), label)


def require(ui, condition, label):
    ui.require(ui.read(expression(both('!peer.failed', condition))) is True, label)


def frame(ui, name, *conditions, layout=None):
    ui.frame(name, expression(both('!peer.failed', *conditions)), layout=layout)


def control_probe(button, guard, *, identity=None, owner=None, focused_only=False, exact_edges=False,
                  selection=False, held_selection=None, row_reader=None):
    context = f'savedRow: ({row_reader}),' if row_reader is not None else ''
    return expression(f"""(() => {{
      const button = {button};
      if (!({both('!peer.failed', guard)})) return {{state:'settle-session-changed'}};
      if ({str(owner is not None).lower()} && !document.hasFocus()) return {{state:'pointer-document-focus'}};
      if (!ownedFocus) return {{state:'settle-focus-lost'}};
      if (!button) return {{state:'settle-target-missing'}};
      const identity = identify(button), owner = identify(active);
      if ({str(identity is not None).lower()} && identity !== {json.dumps(identity)})
        return {{state:'settle-target-changed'}};
      if (!ready(button)) return {{state:'settle-target-disabled'}};
      if ({str(owner is not None).lower()} && owner !== {json.dumps(owner)})
        return {{state:'pointer-owner-lost'}};
      const selection = {str(selection).lower()} ? selectionProof() : null;
      if ({str(selection).lower()} && (selection === null
          || ({str(held_selection is not None).lower()} && JSON.stringify(selection) !==
             JSON.stringify({json.dumps(held_selection)})))) return {{state:'{("pointer-selection" if owner is not None else "selection-changed")}'}};
      const isFocused = focused(button);
      if ({str(focused_only).lower()} && !isFocused) return {{state:'settle-focus-lost'}};
      return {{state: isFocused || {str(owner is not None).lower()} ? {('controlEdge' if exact_edges else 'edge')}(button) : 'traverse',
               {context} identity, owner, selection, box:geometry(button), viewport:viewport()}};
    }})()""")


def control(ui, probe):
    observed = ui.read(probe)
    ui.require(type(observed) is dict and type(observed.get('state')) is str, 'settle-target-changed')
    return observed


def focus(ui, button, label, *, reverse=False, limit=64, guard='true', exact_edges=False, on_focused=None):
    """Traverse once, then settle the exact focused control without another Tab."""
    observed = None
    identity = None
    if exact_edges:
        observed = ui.wait_control(control_probe(button, guard, exact_edges=True))
    else:
        wait(ui, f'({guard}) && ready({button}) && ownedFocus', label)
    for count in range(limit + 1):
        if observed is None:
            observed = control(ui, control_probe(button, guard, identity=identity, exact_edges=exact_edges))
        state = observed['state']
        ui.require(state in ('traverse', 'ready', 'settle-hidden-edge', 'settle-obscured-center',
                             'settle-top-edge', 'settle-bottom-edge', 'settle-horizontal-edge',
                             'settle-vertical-edges'), state)
        identity = observed['identity']
        if state != 'traverse':
            if on_focused:
                on_focused()
            held = control_probe(button, guard, identity=identity, focused_only=True,
                                 exact_edges=exact_edges)
            ui.settle(held)
            return identity
        ui.require(count < limit, 'settle-tab-exhausted')
        ui.key('shift+Tab' if reverse else 'Tab')
        observed = None


def activate(ui, button, label, *, reverse=False, limit=64, guard='true', exact_edges=False, on_focused=None, pointer=False):
    identity = focus(ui, button, label, reverse=reverse, limit=limit, guard=guard,
                     exact_edges=exact_edges, on_focused=on_focused)
    pinned = control_probe(button, guard, identity=identity, focused_only=True,
                           exact_edges=exact_edges)
    if pointer:
        ui.key('shift+Tab')
        owner = ui.read(expression('identify(active)'))
        ui.require(type(owner) is int and owner > 0, 'pointer-owner-lost')
        pin = control_probe(button, guard, identity=identity, owner=owner, selection=True,
                            exact_edges=True)
        stable = ui.settle(pin)
        ui.click(expression(button), pin, stable)
    else:
        ui.key('Return', pinned=pinned)




APPROACH_HIT_TEST = r"""
function clear(element, r) {
  const end = Math.min(innerHeight, r[3]);
  if (end <= r[1]) return true;
  const width = r[2] - r[0], height = r[3] - r[1];
  const style = getComputedStyle(element);
  const corners = ['borderTopLeftRadius', 'borderTopRightRadius',
    'borderBottomLeftRadius', 'borderBottomRightRadius'].map(property => {
      const parts = style[property].trim().split(/\s+/);
      if (parts.length > 2 || !parts.every(part => /^(?:\d+(?:\.\d+)?|\.\d+)(?:px|%)$/.test(part))) return null;
      const length = (part, size) => part.endsWith('%') ? Number.parseFloat(part) * size / 100 : Number.parseFloat(part);
      return [length(parts[0], width), length(parts[1] ?? parts[0], height)];
    });
  if (corners.some(corner => corner === null)) return false;
  const [tl, tr, bl, br] = corners;
  const scale = Math.min(1, width / (tl[0] + tr[0]), width / (bl[0] + br[0]),
    height / (tl[1] + bl[1]), height / (tr[1] + br[1]));
  const curve = ([x, y], depth) => {
    const radius = y * scale;
    return depth >= radius ? 0 : x * scale * (1 - Math.sqrt(1 - (1 - depth / radius) ** 2));
  };
  const inset = Math.min(1, (end - r[1]) / 4);
  const ys = [r[1] + inset, (r[1] + end) / 2, end - inset];
  const sideMidpoint = (r[1] + r[3]) / 2;
  if (sideMidpoint < end) ys.push(sideMidpoint);
  return ys.every(y => {
    const left = r[0] + Math.max(curve(tl, y - r[1]), curve(bl, r[3] - y));
    const right = r[2] - Math.max(curve(tr, y - r[1]), curve(br, r[3] - y));
    if (!(right > left)) return false;
    const inset = Math.min(1, (right - left) / 4);
    return [left + inset, (left + right) / 2, right - inset]
      .every(x => element.contains(document.elementFromPoint(x, y)));
  });
}
"""


def check_pointer_probe(button, guard, *, identity, held=None, chord=False):
    """Observe the original recovery decision and its exact preceding button."""
    predecessor = by_focus('wording-check', 'Check saved CV wording')
    return expression(f"""(() => {{
      const button = {button}, previous = {predecessor};
      const fail = state => ({{state}});
      if (!({both('!peer.failed', guard)})) return fail('settle-session-changed');
      if (!document.hasFocus() || !ready(previous) ||
          previous.tabIndex !== 0 || !previous.matches('button[type="button"]') ||
          !button?.closest('.campaign-cv-draft')?.contains(previous) ||
          !(previous.compareDocumentPosition(button) & Node.DOCUMENT_POSITION_FOLLOWING))
        return fail('check-approach-owner');
      if (!ready(button) || identify(button) !== {json.dumps(identity)})
        return fail('settle-target-changed');
      const labels = document.querySelectorAll('[id="campaign-cv-file-recovery-status"]');
      const label = labels[0];
      if (labels.length !== 1 || !shown(label) || label.parentElement !== button.parentElement ||
          button.getAttribute('aria-describedby') !== label.id || label.textContent.trim() !== {json.dumps(RETAINED)})
        return fail('check-approach-edge');
      const pin = {{target: identify(button), label: identify(label), owner: identify(previous),
        selection: selectionProof(), ledger: JSON.stringify(peer)}};
      if (!pin.target || !pin.label || !pin.owner || !pin.selection) return fail('check-approach-selection');
      const held = {json.dumps(held)};
      if ({str(chord).lower()}) return {{state:'ready', pin}};
      if (!held) return focused(button) && ({decision(button, RETAINED)}) ? {{state:'ready', pin}} :
        fail('check-approach-owner');
      if (!focused(previous) || pin.owner !== held.owner) return fail('check-approach-owner');
      if (pin.target !== held.target || pin.label !== held.label) return fail('settle-target-changed');
      if (JSON.stringify(pin.selection) !== JSON.stringify(held.selection)) return fail('check-approach-selection');
      if (pin.ledger !== held.ledger) return fail('settle-session-changed');
      const root = document.scrollingElement, box = geometry(button), resultBox = geometry(label);
      if (!root || root.scrollWidth > innerWidth || scrollX !== 0 ||
          [box, resultBox].some(r => !(r[0] >= 0 && r[2] <= innerWidth && r[1] >= 0 &&
                                     r[2] > r[0] && r[3] > r[1])) ||
          Math.max(box[3], resultBox[3]) - Math.min(box[1], resultBox[1]) > innerHeight)
        return fail('check-approach-edge');
      {APPROACH_HIT_TEST}
      if (!clear(button, box) || !clear(label, resultBox)) return fail('check-approach-occlusion');
      return {{state:'ready', edge:Math.max(box[3], resultBox[3]) > innerHeight ? 'below' : 'fits',
                identity:pin.target, owner:pin.owner, selection:pin.selection, box, resultBox, viewport:viewport()}};
    }})()""")


def approach_check(ui, button, guard, identity):
    focused_probe = check_pointer_probe(button, guard, identity=identity)
    before = control(ui, focused_probe)
    ui.require(before['state'] == 'ready', before['state'])
    pinned = check_pointer_probe(button, guard, identity=identity, held=before['pin'])
    continuity = check_pointer_probe(button, guard, identity=identity, chord=True)
    stable = ui.approach_check(pinned, reverse=(focused_probe, before, continuity))
    ui.click(expression(button), pinned, stable)


FRAMES = {
    'direct': ('editor', 'reviewed', 'save-decision', 'unconfirmed-decision'),
    'agent': ('editor', 'restored', 'check-decision', 'confirmed'),
}
OUTCOMES = {'direct': 'save-unknown', 'agent': 'check-confirmed'}
POINTERS = {'direct': 2, 'agent': 1}
PHASES = ('today', 'goal', 'route', 'packet', 'draft', 'review', 'save', 'restore', 'check',
          *tuple(dict.fromkeys(frame for frames in FRAMES.values() for frame in frames)))
REASONS = ('invalid-case', 'goal', 'route', 'packet', 'draft', 'review', 'save', 'restore', 'check',
           'identity', 'decision', 'outcome', 'check-approach-owner', 'check-approach-selection',
           'check-approach-edge', 'check-approach-occlusion', 'check-approach-input', 'check-approach-limit',
           'check-approach-arm', 'check-approach-check-owner', 'check-approach-wording-owner',
           'check-approach-key-phase', 'check-approach-unrelated-input', 'check-approach-finish')

GOAL = 'Review my application'
TITLE = 'Warehouse role'
WORDING = 'Recorded each delivery before dispatch.'
FILE = 'CV variant.docx'
FILE_ID = '00000000-0000-4000-8000-000000000851'
RECOVERY = 'This file save is unconfirmed. Check this file save for its receipt.'
PENDING = 'An earlier file save is unconfirmed. Its original receipt is available in document review history when confirmed.'
RETAINED = 'Revision 2. Check the original file save.'
REVIEWED = '[data-cv-text="reviewed-revision"]'


def by_focus(key, title=None):
    return node(f'[data-cv-focus="{key}"]', title)


def review_state(phase, reviews, saves, checks, outcome, identity):
    return both(f'peer.phase === {json.dumps(phase)}', 'peer.failed === false',
                f'peer.draftReads === 2 && peer.reviews === {reviews} && peer.saves === {saves} && peer.checks === {checks}',
                f'peer.outcome === {json.dumps(outcome)}',
                'Object.keys(peer.identity || {}).length === 8',
                *(f'peer.identity[{json.dumps(name)}] === {json.dumps(value)}' for name, value in identity.items()))


def decision(button, text):
    # The same action owns one complete, visible plain description and no
    # horizontal overflow. The whole target and reading position must fit.
    return f"""(() => {{
      const button = {button};
      if (!ready(button) || !focused(button) || !unobscured(button)) return false;
      const ids = (button.getAttribute('aria-describedby') || '').trim().split(/\\s+/).filter(Boolean);
      if (ids.length !== 1) return false;
      const nodes = [...document.querySelectorAll('[id]')].filter(e => e.id === ids[0]);
      if (nodes.length !== 1 || !shown(nodes[0]) || !inView(nodes[0]) || nodes[0].textContent.trim() !== {json.dumps(text)}) return false;
      if (!button.parentElement?.contains(nodes[0])) return false;
      const style = getComputedStyle(button), r = button.getBoundingClientRect();
      const outline = parseFloat(style.outlineWidth) + Math.max(0, parseFloat(style.outlineOffset));
      const root = document.scrollingElement;
      return style.outlineStyle !== 'none' && Number.isFinite(outline) && outline > 0 &&
        r.left >= outline && r.top >= outline && r.right + outline <= innerWidth && r.bottom + outline <= innerHeight &&
        (!root || root.scrollWidth <= innerWidth) && scrollX === 0;
    }})()"""


def save_decision(button, text):
    return f"""(() => {{
      const button = {button};
      const description = one({json.dumps(REVIEWED)}, {json.dumps(text)});
      if (!ready(button) || !focused(button) || !unobscured(button) || !shown(description) || !inView(description) ||
          button.parentElement !== description.parentElement || button.id !== 'campaign-cv-save-document' ||
          description.id !== 'campaign-cv-reviewed-revision' ||
          button.getAttribute('aria-labelledby') !== button.id + ' ' + description.id ||
          document.querySelectorAll('[id="campaign-cv-save-document"]').length !== 1 ||
          document.querySelectorAll('[id="campaign-cv-reviewed-revision"]').length !== 1) return false;
      const style = getComputedStyle(button), r = button.getBoundingClientRect();
      const outline = parseFloat(style.outlineWidth) + Math.max(0, parseFloat(style.outlineOffset));
      const root = document.scrollingElement;
      return style.outlineStyle !== 'none' && Number.isFinite(outline) && outline > 0 &&
        r.left >= outline && r.top >= outline && r.right + outline <= innerWidth && r.bottom + outline <= innerHeight &&
        (!root || root.scrollWidth <= innerWidth) && scrollX === 0;
    }})()"""


def identity(ui):
    value = ui.read(expression("(!peer.failed && peer.draftReads === 2) ? peer.identity : null"))
    expected = {'goalId': '00000000-0000-4000-8000-000000000203',
                'campaignId': '00000000-0000-4000-8000-000000000201',
                'assessmentId': '00000000-0000-4000-8000-000000000202',
                'draftId': '00000000-0000-4000-8000-000000000209', 'revision': 2,
                'operationId': '00000000-0000-4000-8000-000000000242',
                'reviewDigest': 'a' * 64, 'fileVersionId': FILE_ID}
    ui.require(type(value) is dict and value == expected, 'identity')
    return value


def visit(ui, phase, pointer):
    ui.require(phase in FRAMES and type(pointer) is bool, 'invalid-case')
    ui.phase('today')
    recent = node('#main-content button[data-action="open-recent"][data-goal-id="00000000-0000-4000-8000-000000000203"]', 'Open goal')
    entry = both(exact('#main-content h1', 'Today'), f'ready({recent})',
                 f'{recent}?.getAttribute("aria-label") === {json.dumps("Open goal, " + GOAL + ", Most recent goal")}')
    wait(ui, entry, 'goal')
    activate(ui, recent, 'goal', guard=entry)
    ui.phase('goal')
    wait(ui, exact('#main-content h1', GOAL), 'goal')
    ui.phase('route')
    if phase == 'agent':
        activate(ui, node('[data-action="open-agent"]'), 'route')
        activate(ui, node('button', 'Review campaign documents'), 'route')
        activate(ui, node('button', 'Warehouse role · Synthetic employer · Publication greenhouse / sample / 42'), 'route')
    else:
        activate(ui, node('button', 'Prepare application'), 'route')
        activate(ui, node('button', 'Review documents for this vacancy'), 'route')
    ui.phase('packet')
    activate(ui, node('[data-packet-focus="prepare-material"]', 'Prepare a document from confirmed facts'), 'packet')
    activate(ui, node('button', 'Open saved CV draft'), 'draft')
    ui.phase('draft')
    wait(ui, both(exact('[data-cv-focus="heading"]', 'Campaign CV draft'), 'peer.draftReads === 2'), 'draft')
    key = identity(ui)
    initial = review_state(phase, 0, 0, 0, 'none', key)
    require(ui, both(initial, exact('[data-cv-focus="heading"]', 'Campaign CV draft'),
                     f'app.textContent.includes({json.dumps(WORDING)})'), 'draft')
    frame(ui, 'editor', initial)
    check = by_focus('file-check', 'Check this file save')
    if phase == 'direct':
        ui.phase('review')
        activate(ui, by_focus('present-file', 'Review CV file'), 'review', guard=initial, pointer=pointer)
        reviewed = review_state(phase, 1, 0, 0, 'none', key)
        wait(ui, both(reviewed, exact(REVIEWED, 'Reviewed revision 2. File not yet saved.')), 'review')
        frame(ui, 'reviewed', reviewed)
        save = by_focus('save-file', 'Save this document')
        focus(ui, save, 'save', guard=reviewed, exact_edges=True)
        save_description = 'Reviewed revision 2. File not yet saved.'
        frame(ui, 'save-decision', reviewed, save_decision(save, save_description))
        ui.phase('save')
        activate(ui, save, 'save', guard=reviewed, exact_edges=True, pointer=pointer)
        pending = review_state(phase, 1, 1, 0, 'save-unknown', key)
        wait(ui, both(pending, f'!!{check}'), 'save')
        focus(ui, check, 'save', guard=pending, exact_edges=True)
        frame(ui, 'unconfirmed-decision', pending, decision(check, RECOVERY))
        require(ui, pending, 'outcome')
        return OUTCOMES[phase]
    ui.phase('restore')
    restored = review_state(phase, 0, 0, 0, 'none', key)
    wait(ui, both(restored, exact('[data-cv-focus="file-held"]', 'CV file save unconfirmed'), f'!!{check}',
                  f'app.textContent.includes({json.dumps(PENDING)})'), 'restore')
    frame(ui, 'restored', restored)
    compact_pointer = pointer and (ui.width, ui.height, ui.zoom) == (600, 480, 200)
    if compact_pointer:
        ui.phase('check-decision')
    check_identity = focus(ui, check, 'check', guard=restored, exact_edges=True)
    if compact_pointer:
        frame(ui, 'check-decision', restored, decision(check, RETAINED),
              f'identify({check}) === {json.dumps(check_identity)}')
    else:
        frame(ui, 'check-decision', restored, decision(check, RETAINED))
    ui.phase('check')
    if compact_pointer:
        approach_check(ui, check, restored, check_identity)
    else:
        activate(ui, check, 'check', guard=restored, exact_edges=True, pointer=pointer)
    confirmed = review_state(phase, 0, 0, 1, 'check-confirmed', key)
    saved = by_focus('file-saved')
    wait(ui, both(confirmed, f'!!{saved}', f'{saved}.textContent.includes({json.dumps(FILE)})',
                  f'{saved}.textContent.includes({json.dumps(FILE_ID)})',
                  f'{saved}.textContent.includes("Revision 2 · 2310 bytes")'), 'check')
    frame(ui, 'confirmed', confirmed, f'focused({saved})', f'inView({saved})',
          f'{saved}.textContent.includes({json.dumps(FILE)})',
          f'{saved}.textContent.includes({json.dumps(FILE_ID)})',
          f'{saved}.textContent.includes("Revision 2 · 2310 bytes")')
    require(ui, confirmed, 'outcome')
    return OUTCOMES[phase]
