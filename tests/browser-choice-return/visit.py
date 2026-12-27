"""Navigate the unchanged renderer using the isolated window's real input."""

import json


GOAL = 'Synthetic river survey applications'
TITLE = 'Synthetic coastal survey assistant'
REFERENCE = '00000000-0000-4000-8000-000000000610'
MOTIVATIONS = {
    1: 'I want to learn how daily river observations support restoration decisions.',
    2: 'I want to understand how careful field notes help teams notice changes in water levels.',
}
WARNING = 'The previously selected Browser listing is no longer the current choice for this session.'
FRAMES = ('agent-original', 'version-one', 'focused-version-two', 'version-two', 'where-settings-returned', 'current-result', 'second-return')
VERSION_STEPS = ('navigate', 'choose', 'read-cv', 'read-letter', 'frame')
VERSION_PHASES = tuple(f'version-{number}-{step}' for number in ('one', 'two') for step in VERSION_STEPS)
PHASES = ('today', 'agent-original', 'version-one', 'version-two', 'pending-handback', 'settings-first',
          'returned-pending', 'current-reply', 'earlier-reply', 'settings-second', 'second-return', *VERSION_PHASES)
OUTCOMES = ('changed-refused', 'unchanged-selected', 'original-changed-selected', 'original-unchanged-selected')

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
const peer = window.choiceVisit.inspect();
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
                  selection=False, held_selection=None, read_row=False):
    context = """savedRow: [button.closest('.packet-history'), button.parentElement,
                     one('time', null, button.parentElement),
                     one('strong', null, button.closest('.packet-history'))].map(identify),""" if read_row else ''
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


def activate(ui, button, label, *, reverse=False, limit=64, guard='true', exact_edges=False, on_focused=None):
    identity = focus(ui, button, label, reverse=reverse, limit=limit, guard=guard,
                     exact_edges=exact_edges, on_focused=on_focused)
    pinned = control_probe(button, guard, identity=identity, focused_only=True,
                           exact_edges=exact_edges)
    if exact_edges:
        ui.key('Return', pinned=pinned)
    else:
        held = control(ui, pinned)
        ui.require(held['state'] == 'ready', held['state'])
        ui.key('Return')


SETTINGS = node('header .workspace-nav button[data-focus="nav-settings"]', 'Settings')
SETTINGS_BACK = node('#main-content [data-action="back-settings"]', 'Back')
SETTINGS_HEADING = node('#main-content h1[data-focus="settings-heading"]', 'Settings')
AGENT_HEADING = node('#main-content .agent-session h1', 'Agent session')
AGENT = both(f'!!{AGENT_HEADING}', exact('#main-content .agent-session .agent-heading .intro', GOAL),
             '!app.querySelector(".packet-editor")')
CONNECTIONS = node('#main-content .agent-session button[data-agent-focus="connections"]', 'Open Connections')
AGENT_BACK = node('#main-content .agent-session button[data-agent-focus="back"]', 'Back to goal')
CHECK_SESSION = node('#main-content .agent-session button[data-agent-focus="check-session"]', 'Check session')
RESUME = node('#main-content .agent-session button[data-agent-focus="open-packet"]', 'Prepare or reopen CV and letter')
PACKET = '.packet-editor.captured-packet'
PACKET_HEADING = node(PACKET + ' > h2', 'Application packet')
USE = node(PACKET + ' button', 'Use this version in agent session')
MATERIAL = '#main-content .agent-session #agent-packet-version-choice'
MATERIAL_REFERENCE = exact('#main-content .agent-session #agent-packet-reference', 'Reference ' + REFERENCE)
WARNING_SELECTOR = '#main-content .agent-session [role="status"], #main-content .agent-session [role="alert"]'
WARNING_NODE = node(WARNING_SELECTOR, WARNING)


def material(version):
    if version is None:
        return exact(MATERIAL, 'Choose a reviewed version for ' + TITLE + '.')
    return exact(MATERIAL, f'Selected reviewed version {version} for {TITLE}.')


def packet_version(version):
    heading = f'CV and letter · Version {version} · ' + ('Earlier copy' if version == 1 else 'Latest saved')
    saved = f'Saved 2026-12-0{version}T11:01:00.000Z · evidence reviewed 2026-12-0{version}T11:00:00.000Z'
    return both(f'!!{PACKET_HEADING}', exact(PACKET + ' > h3', heading), exact(PACKET + ' > p', saved),
                exact(PACKET + ' .packet-listing > h3', TITLE),
                exact(PACKET + ' .packet-listing > p:first-child', GOAL + ' · Browser'),
                exact(PACKET + ' .packet-listing > p:last-of-type', 'Receipt ' + REFERENCE),
                f'peer.openedVersion === {version}', 'peer.sessionReads === 1', 'peer.updateCount === 0',
                '!peer.currentPending', '!peer.earlierPending', '!peer.currentReleased', '!peer.earlierReleased')


def described_copy(heading, version):
    label = f'Version {version} · ' + ('Earlier copy' if version == 1 else 'Latest saved')
    return """((title, expected) => {
        if (!focused(title) || !unobscured(title)) return false;
        const section = title.parentElement;
        const tags = section.querySelectorAll(':scope > .packet-document-version');
        const tag = title.previousElementSibling;
        return tags.length === 1 && tags[0] === tag && unobscured(tag)
          && tag.textContent.trim() === expected && !!tag.id
          && title.getAttribute('aria-describedby') === tag.id
          && document.getElementById(tag.id) === tag
          && [...document.querySelectorAll('[id]')].filter(e => e.id === tag.id).length === 1;
    })(""" + heading + ', ' + json.dumps(label) + ')'


def read_documents(ui, version, phase, *, original):
    receipt = packet_version(version)
    for name, step in (('CV', 'read-cv'), ('Cover letter', 'read-letter')):
        ui.phase(f'{phase}-{step}')
        read = node(PACKET + ' [data-packet-read-document]', 'Read ' + name.lower() if name != 'CV' else 'Read CV')
        heading = node(PACKET + ' .packet-document-heading', name)
        section = heading + '?.parentElement'
        if name == 'CV':
            content = both(exact('h4', 'Synthetic River Applicant', section), exact('h4', TITLE, section),
                           exact('p', 'Logged water levels in the practice wetland notebook.', section))
        else:
            content = both(exact('h4', 'Application for ' + TITLE, section), exact('p', 'Dear hiring team,', section),
                           exact('p', MOTIVATIONS[version], section), absent('p', MOTIVATIONS[3 - version], section))
        proof = both(receipt, f'focused({heading})', f'inView({heading})', content)
        if not original:
            proof = both(proof, described_copy(heading, version))
        activate(ui, read, 'read-saved-document', reverse=name != 'CV', limit=28, guard=receipt, exact_edges=True)
        wait(ui, proof, 'saved-document-identity')
    identity = ui.read(expression(f'({both("!peer.failed", proof)}) ? identify({heading}) : null'))
    ui.require(type(identity) is int and identity > 0, 'settle-target-changed')
    return both(proof, f'identify({heading}) === {identity}')


def enter_settings(ui, *, pointer, waiting, settled=None, updates=0):
    if waiting:
        pending = both('peer.sessionReads === 2', 'peer.earlierPending', '!peer.currentPending',
                       '!peer.currentReleased', '!peer.earlierReleased', 'peer.updateCount === 0')
        guard = both(AGENT, pending)
    else:
        pending = both('peer.sessionReads === 3', '!peer.currentPending', '!peer.earlierPending',
                       'peer.earlierReleased', 'peer.currentReleased', f'peer.updateCount === {updates}')
        guard = both(AGENT, pending, settled)
    require(ui, guard, 'settings-departure')
    if pointer:
        pointer_start = both(guard, f'!focused({SETTINGS})', '!!active?.closest("#main-content .agent-session")')
        ui.require(ui.read(expression(both('!peer.failed', pointer_start))) is True, 'pointer-settings-target')
        seed = control(ui, control_probe(SETTINGS, pointer_start, selection=True))
        ui.require(seed['state'] == 'traverse', seed['state'])
        identity, owner = seed['identity'], seed['owner']
        pinned = control_probe(SETTINGS, guard, identity=identity, owner=owner,
                               selection=True, held_selection=seed['selection'])
        first = control(ui, pinned)
        if first['state'] == 'settle-hidden-edge':
            ui.key('Home')
        else:
            ui.require(first['state'] in ('ready', 'settle-obscured-center'), first['state'])
        stable = ui.settle(pinned)
        allowed = both('!peer.failed', pointer_start, f'identify({SETTINGS}) === {identity}', f'identify(active) === {owner}',
                       f'ready({SETTINGS})', f'unobscured({SETTINGS})')
        ui.click(expression(f'{allowed} ? {SETTINGS} : null'), pinned, stable)
    else:
        activate(ui, SETTINGS, 'keyboard-settings-target', reverse=True, guard=guard)
    arrival = both(f'focused({SETTINGS_HEADING})', f'ready({SETTINGS_BACK})', pending)
    wait(ui, arrival, 'settings-arrival')
    activate(ui, SETTINGS_BACK, 'settings-back', limit=12,
             guard=both(f'!!{SETTINGS_HEADING}', pending))


def result_context(button, target, correct, control_id):
    return f"""
      const button = {button}, result = {target};
      if (!({both('!peer.failed', correct)})) return {{state:'settle-session-changed'}};
      if (!button || identify(button) !== {control_id}) return {{state:'settle-target-changed'}};
      if (!focused(button) || !ready(button)) return {{state:'settle-focus-lost'}};
      const originalResult = identify(result);
      if (originalResult === null) return {{state:'settle-result-changed'}};
    """


def result_probe(context, result_id):
    return expression(f"""(() => {{
      {context}
      if (originalResult !== {result_id}) return {{state:'settle-result-changed'}};
      const state = edge(button);
      if (state !== 'ready') return {{state}};
      const box = geometry(button), resultBox = geometry(result);
      const top = Math.min(box[1], resultBox[1]), bottom = Math.max(box[3], resultBox[3]);
      if (resultBox[0] < 0 || resultBox[2] > innerWidth || bottom - top > innerHeight)
        return {{state:'settle-result-unreachable'}};
      const together = top >= 0 && bottom <= innerHeight;
      if (together && !unobscured(result)) return {{state:'settle-obscured-center'}};
      const arrow = !together && top < 0 ? 'Up' : !together ? 'Down' : null;
      const room = arrow === 'Up' ? innerHeight - box[3] : box[1];
      if (arrow && (room < 64 || button.tagName !== 'BUTTON' || button.isContentEditable ||
          button.getAttribute('aria-haspopup') || document.getSelection()?.isCollapsed !== true))
        return {{state:'settle-result-unreachable'}};
      return {{state:'ready', identity:identify(result), owner:identify(button), box, resultBox,
               viewport:viewport(), arrow}};
    }})()""")


def reveal_result(ui, button, target, correct, control_id):
    context = result_context(button, target, correct, control_id)
    seed = control(ui, expression("(() => {" + context + "return {state:'ready', resultId:originalResult};})()"))
    ui.require(seed['state'] == 'ready', seed['state'])
    result_id = seed.get('resultId')
    ui.require(type(result_id) is int and result_id > 0, 'settle-result-changed')
    probe = result_probe(context, result_id)
    current = ui.settle(probe)
    movement = None
    for count in range(5):
        arrow = current['arrow']
        if arrow is None:
            visible = both(f'identify({button}) === {control_id}', f'identify({target}) === {result_id}',
                           f'focused({button})', f'unobscured({button})', f'unobscured({target})')
            return visible, (probe, movement, current)
        ui.require(count < 4 and arrow in ('Up', 'Down'), 'settle-result-unreachable')
        movement = (current, arrow)
        ui.key(arrow)
        current = ui.settle(probe, after=current, direction=arrow)


def saved_version_context(select, context):
    """The original row, date and Agent selection must survive the capture."""
    history, row, date, marker = context
    return f"""(() => {{
      const button = {select};
      if (!ready(button)) return false;
      const history = button.closest('.packet-history'), row = button.parentElement;
      const date = one('time', null, row), marker = one('strong', null, history);
      const time = '2026-12-02T11:01:00.000Z';
      if (identify(history) !== {history} || identify(row) !== {row}
          || identify(date) !== {date} || identify(marker) !== {marker}
          || !shown(row) || !row.matches('li') || !history.contains(row)
          || row.querySelectorAll('button').length !== 1 || row.querySelectorAll('time').length !== 1
          || date.dateTime !== time || date.textContent !== time
          || marker.textContent !== 'Selected in Agent · Version 1'
          || !one('button', 'Open saved version 1', marker.closest('li'))
          || row.contains(marker)) return false;
      const r = button.getBoundingClientRect(), outer = row.getBoundingClientRect();
      const style = getComputedStyle(button);
      const edge = parseFloat(style.outlineWidth) + Math.max(0, parseFloat(style.outlineOffset));
      if (style.outlineStyle === 'none' || !Number.isFinite(edge) || edge <= 0 ||
          r.left < edge || r.top < edge || r.right + edge > innerWidth || r.bottom + edge > innerHeight)
        return false;
      const required = Math.max(outer.bottom, r.bottom + edge) - Math.min(outer.top, r.top - edge);
      return required > innerHeight || (inView(row) && inView(date));
    }})()"""


def visit(ui, changed, pointer, original):
    """Observe exactly one synthetic goal and two Settings returns."""
    ui.require(all(type(value) is bool for value in (changed, pointer, original)), 'invalid-visit-case')
    if original:
        outcome = 'original-changed-selected' if changed else 'original-unchanged-selected'
    else:
        outcome = 'changed-refused' if changed else 'unchanged-selected'
    rejected = changed and not original
    updates = 0 if rejected else 1
    expected_return = CONNECTIONS if original else SETTINGS
    moved = CHECK_SESSION if original else AGENT_BACK

    ui.phase('today')
    recent = node('#main-content button[data-action="open-recent"][data-goal-id="00000000-0000-4000-8000-000000000601"]', 'Open goal')
    wait(ui, both(exact('#main-content h1', 'Today'), f'ready({recent})',
                  f'{recent}?.getAttribute("aria-label") === {json.dumps("Open goal, " + GOAL + ", Most recent goal")}'),
         'saved-goal-ready')
    activate(ui, recent, 'open-saved-goal')
    wait(ui, exact('#main-content h1', GOAL), 'original-goal-heading')
    activate(ui, node('#main-content button[data-action="open-agent"]', 'Open agent session'), 'open-original-agent')

    ui.phase('agent-original')
    initial = both(AGENT, material(1), MATERIAL_REFERENCE, 'peer.sessionReads === 1', 'peer.updateCount === 0')
    wait(ui, initial, 'selected-original-version')
    resume_id = focus(ui, RESUME, 'reopen-original-packet', guard=initial)
    resume = both(initial, f'focused({RESUME})', f'identify({RESUME}) === {resume_id}')
    frame(ui, 'agent-original', resume, f'unobscured({RESUME})')
    activate(ui, RESUME, 'reopen-original-packet', guard=resume)

    for version, label in ((1, 'version-one'), (2, 'version-two')):
        ui.phase(f'{label}-navigate')
        select = node(PACKET + ' .packet-history button', f'Open saved version {version}')
        opening = both(f'!!{PACKET_HEADING}', f'peer.openedVersion === {"null" if version == 1 else 1}',
                       'peer.sessionReads === 1', 'peer.updateCount === 0')
        if version == 1:
            activate(ui, select, 'open-saved-version', guard=opening, exact_edges=True,
                     on_focused=lambda: ui.phase(f'{label}-choose'))
        else:
            identity = focus(ui, select, 'open-saved-version', guard=opening, exact_edges=True,
                             on_focused=lambda: ui.phase(f'{label}-choose'))
            observed = control(ui, control_probe(select, opening, identity=identity, focused_only=True,
                                                 exact_edges=True, selection=True, read_row=True))
            ui.require(observed['state'] == 'ready', observed['state'])
            context = observed.get('savedRow')
            ui.require(type(context) is list and len(context) == 4 and all(type(n) is int and n > 0 for n in context)
                       and len(set(context + [identity])) == 5 and type(observed.get('box')) is list
                       and type(observed.get('selection')) is list and type(observed.get('viewport')) is list,
                       'settle-target-changed')
            box, selection = observed['box'], observed['selection']
            held = both(opening, packet_version(1), 'peer.openedVersions.join(",") === "1"',
                        saved_version_context(select, context),
                        f'JSON.stringify(geometry({select})) === {json.dumps(json.dumps(box, separators=(",", ":")))}',
                        f'JSON.stringify(viewport()) === {json.dumps(json.dumps(observed["viewport"], separators=(",", ":")))}')
            pinned = control_probe(select, held, identity=identity, focused_only=True, exact_edges=True,
                                   selection=True, held_selection=selection)
            frame(ui, 'focused-version-two', held, f'identify({select}) === {identity}', f'focused({select})',
                  f'unobscured({select})', f'JSON.stringify(selectionProof()) === {json.dumps(json.dumps(selection, separators=(",", ":")))}')
            ui.key('Return', pinned=pinned)
        wait(ui, packet_version(version), 'matching-saved-version')
        proof = read_documents(ui, version, label, original=original)
        ui.phase(f'{label}-frame')
        frame(ui, label, proof, f'peer.openedVersions.join(",") === {json.dumps("1" if version == 1 else "1,2")}')

    ui.phase('pending-handback')
    activate(ui, USE, 'choose-second-version', guard=both(packet_version(2), 'peer.sessionReads === 1', 'peer.updateCount === 0'))
    wait(ui, both(AGENT, 'peer.sessionReads === 2', 'peer.earlierPending', '!peer.currentPending',
                  'peer.updateCount === 0'), 'older-session-pending')
    ui.phase('settings-first')
    enter_settings(ui, pointer=pointer, waiting=True)

    ui.phase('returned-pending')
    pending = both(AGENT, 'peer.sessionReads === 3', 'peer.currentPending', 'peer.earlierPending',
                   '!peer.currentReleased', '!peer.earlierReleased', 'peer.updateCount === 0',
                   f'focused({expected_return})', f'inView({expected_return})')
    wait(ui, pending, 'first-return-owner')
    frame(ui, 'where-settings-returned', pending)
    ui.key('Tab')
    before_reply = both(AGENT, 'peer.sessionReads === 3', 'peer.currentPending', 'peer.earlierPending',
                        '!peer.currentReleased', '!peer.earlierReleased', 'peer.updateCount === 0', f'focused({moved})')
    wait(ui, before_reply, 'new-focus-before-reply')
    moved_id = ui.read(expression(f'({both("!peer.failed", before_reply)}) ? identify({moved}) : null'))
    ui.require(type(moved_id) is int and moved_id > 0, 'settle-focus-lost')
    retained_focus = both(f'focused({moved})', f'identify({moved}) === {moved_id}')

    ui.phase('current-reply')
    release_current = both('!peer.failed', before_reply, retained_focus, 'window.choiceVisit.releaseCurrent()')
    ui.require(ui.read(expression(release_current)) is True, 'release-current')
    correct = both(AGENT, material(None if rejected else 2), MATERIAL_REFERENCE,
                   exact(WARNING_SELECTOR, WARNING) if rejected else absent(WARNING_SELECTOR, WARNING),
                   f'peer.updateCount === {updates}')
    before_earlier = both(correct, retained_focus, 'peer.sessionReads === 3', 'peer.currentReleased',
                          '!peer.currentPending', 'peer.earlierPending', '!peer.earlierReleased')
    wait(ui, before_earlier, 'current-reply-result')

    ui.phase('earlier-reply')
    release_earlier = both('!peer.failed', before_earlier, 'window.choiceVisit.releaseEarlier()')
    ui.require(ui.read(expression(release_earlier)) is True, 'release-earlier')
    wait(ui, both(correct, retained_focus, 'peer.currentReleased', 'peer.earlierReleased'), 'older-reply-no-effect')
    settled = both(correct, 'peer.sessionReads === 3', 'peer.currentReleased', 'peer.earlierReleased',
                   '!peer.currentPending', '!peer.earlierPending')
    button = CHECK_SESSION if rejected else RESUME
    result = WARNING_NODE if rejected else node(MATERIAL)
    reader = focus(ui, button, 'result-reading-control', guard=settled)
    visible, layout = reveal_result(ui, button, result, settled, reader)
    frame(ui, 'current-result', settled, visible, layout=layout)

    ui.phase('settings-second')
    enter_settings(ui, pointer=pointer, waiting=False, settled=settled, updates=updates)
    ui.phase('second-return')
    final = both(AGENT, material(None if rejected else 2), MATERIAL_REFERENCE,
                 absent(WARNING_SELECTOR, WARNING), f'focused({expected_return})', f'inView({expected_return})',
                 'peer.sessionReads === 4', 'peer.secondReturn', 'peer.currentReleased', 'peer.earlierReleased',
                 f'peer.updateCount === {updates}', 'peer.openedVersions.join(",") === "1,2"')
    wait(ui, final, 'second-return-owner')
    frame(ui, 'second-return', final)
    return outcome
