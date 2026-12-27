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




FRAMES = {
    'direct': ('editor', 'reviewed', 'save-decision', 'unconfirmed-decision'),
    'agent': ('editor', 'restored', 'check-decision', 'confirmed'),
}
OUTCOMES = {'direct': 'save-unknown', 'agent': 'check-confirmed'}
POINTERS = {'direct': 2, 'agent': 1}
PHASES = ('today', 'goal', 'route', 'packet', 'draft', 'review', 'save', 'restore', 'check',
          *tuple(dict.fromkeys(frame for frames in FRAMES.values() for frame in frames)))
REASONS = ('invalid-case', 'goal', 'route', 'packet', 'draft', 'review', 'save', 'restore', 'check',
           'identity', 'decision', 'outcome')

GOAL = 'Review my application'
TITLE = 'Warehouse role'
WORDING = 'Recorded each delivery before dispatch.'
FILE = 'CV variant.docx'
FILE_ID = '00000000-0000-4000-8000-000000000851'
RECOVERY = 'This file save is unconfirmed. Check this file save for its receipt.'
PENDING = 'An earlier file save is unconfirmed. Its original receipt is available in document review history when confirmed.'
RETAINED = 'Revision 2. Check the original file save.'
EDITOR = '#main-content .campaign-cv-editor'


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
      const description = one('[data-cv-focus="reviewed-revision"]', {json.dumps(text)});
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
        wait(ui, both(reviewed, exact('[data-cv-focus="reviewed-revision"]', 'Reviewed revision 2. File not yet saved.')), 'review')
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
    focus(ui, check, 'check', guard=restored, exact_edges=True)
    frame(ui, 'check-decision', restored, decision(check, RETAINED))
    ui.phase('check')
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
