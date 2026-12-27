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
FRAMES = ('agent-original', 'version-one', 'version-two', 'where-settings-returned', 'current-result', 'second-return')
PHASES = ('today', 'agent-original', 'version-one', 'version-two', 'pending-handback', 'settings-first',
          'returned-pending', 'current-reply', 'earlier-reply', 'settings-second', 'second-return')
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
const active = document.activeElement;
const ownedFocus = document.hasFocus() && (active === document.body || shown(active));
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


def frame(ui, name, *conditions):
    ui.frame(name, expression(both('!peer.failed', *conditions)))


def focus(ui, button, label, *, reverse=False, limit=64):
    """Traverse the original tab order and stop before sending an action key."""
    wait(ui, f'ready({button}) && ownedFocus', label)
    for count in range(limit + 1):
        guarded = both('!peer.failed', 'ownedFocus', f'ready({button})')
        state = ui.read(expression(f'({guarded}) ? '
                                   f'(focused({button}) ? (inView({button}) ? 2 : 0) : 1) : 0'))
        if type(state) is int and state == 2:
            return
        ui.require(type(state) is int and state == 1 and count < limit, label)
        ui.key('shift+Tab' if reverse else 'Tab')


def activate(ui, button, label, *, reverse=False, limit=64):
    focus(ui, button, label, reverse=reverse, limit=limit)
    require(ui, both(f'focused({button})', f'inView({button})', f'ready({button})'), label)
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
                f'peer.openedVersion === {version}')


def read_documents(ui, version):
    receipt = packet_version(version)
    for name in ('CV', 'Cover letter'):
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
        activate(ui, read, 'read-saved-document', reverse=name != 'CV', limit=28)
        wait(ui, proof, 'saved-document-identity')
    return proof


def enter_settings(ui, *, pointer, waiting):
    pending = 'peer.earlierPending && !peer.currentPending' if waiting else 'peer.earlierReleased && peer.currentReleased'
    require(ui, both(AGENT, pending), 'settings-departure')
    if pointer:
        if ui.read(expression(f'inView({SETTINGS})')) is not True:
            ui.key('Home')
        allowed = both(AGENT, pending, 'ownedFocus', f'!focused({SETTINGS})',
                       '!!active?.closest("#main-content .agent-session")',
                       f'ready({SETTINGS})', f'unobscured({SETTINGS})')
        require(ui, allowed, 'pointer-settings-target')
        ui.click(expression(f'{allowed} ? {SETTINGS} : null'))
    else:
        activate(ui, SETTINGS, 'keyboard-settings-target', reverse=True)
    wait(ui, both(f'focused({SETTINGS_HEADING})', f'ready({SETTINGS_BACK})', pending), 'settings-arrival')
    activate(ui, SETTINGS_BACK, 'settings-back', limit=12)


def reveal_result(ui, target, label):
    for count in range(5):
        position = ui.read(expression(
            f'!peer.failed && ownedFocus && shown({target}) ? '
            f'(inView({target}) ? 2 : ({target}.getBoundingClientRect().top < 0 ? -1 : 1)) : 0'))
        if type(position) is int and position == 2:
            return
        ui.require(type(position) is int and position in (-1, 1) and count < 4, label)
        ui.key('Page_Up' if position < 0 else 'Page_Down')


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
    focus(ui, RESUME, 'reopen-original-packet')
    frame(ui, 'agent-original', initial, f'focused({RESUME}) && inView({RESUME})')
    activate(ui, RESUME, 'reopen-original-packet')

    for version, label in ((1, 'version-one'), (2, 'version-two')):
        ui.phase(label)
        select = node(PACKET + ' .packet-history button', f'Open saved version {version}')
        wait(ui, both(f'!!{PACKET_HEADING}', f'ready({select})'), 'saved-version-available')
        activate(ui, select, 'open-saved-version')
        wait(ui, packet_version(version), 'matching-saved-version')
        proof = read_documents(ui, version)
        frame(ui, label, proof, f'peer.openedVersions.join(",") === {json.dumps("1" if version == 1 else "1,2")}')

    ui.phase('pending-handback')
    activate(ui, USE, 'choose-second-version')
    wait(ui, both(AGENT, 'peer.sessionReads === 2', 'peer.earlierPending', '!peer.currentPending',
                  'peer.updateCount === 0'), 'older-session-pending')
    ui.phase('settings-first')
    enter_settings(ui, pointer=pointer, waiting=True)

    ui.phase('returned-pending')
    pending = both(AGENT, 'peer.sessionReads === 3', 'peer.currentPending', 'peer.earlierPending',
                   'peer.updateCount === 0', f'focused({expected_return})', f'inView({expected_return})')
    wait(ui, pending, 'first-return-owner')
    frame(ui, 'where-settings-returned', pending)
    ui.key('Tab')
    wait(ui, both(AGENT, 'peer.currentPending', 'peer.earlierPending', f'focused({moved})'), 'new-focus-before-reply')

    ui.phase('current-reply')
    ui.require(ui.read('window.choiceVisit.releaseCurrent()') is True, 'release-current')
    correct = both(AGENT, material(None if rejected else 2), MATERIAL_REFERENCE,
                   exact(WARNING_SELECTOR, WARNING) if rejected else absent(WARNING_SELECTOR, WARNING),
                   f'peer.updateCount === {updates}')
    wait(ui, both(correct, f'focused({moved})', 'peer.currentReleased', 'peer.earlierPending'), 'current-reply-result')

    ui.phase('earlier-reply')
    ui.require(ui.read('window.choiceVisit.releaseEarlier()') is True, 'release-earlier')
    wait(ui, both(correct, f'focused({moved})', 'peer.currentReleased', 'peer.earlierReleased'), 'older-reply-no-effect')
    if rejected:
        focus(ui, CHECK_SESSION, 'result-reading-control')
        reveal_result(ui, WARNING_NODE, 'warning-not-in-view')
        frame(ui, 'current-result', correct, f'focused({CHECK_SESSION})', f'inView({WARNING_NODE})')
    else:
        focus(ui, RESUME, 'selected-version-in-view')
        reveal_result(ui, node(MATERIAL), 'selection-not-in-view')
        frame(ui, 'current-result', correct, f'focused({RESUME})', f'inView({node(MATERIAL)})')

    ui.phase('settings-second')
    enter_settings(ui, pointer=pointer, waiting=False)
    ui.phase('second-return')
    final = both(AGENT, material(None if rejected else 2), MATERIAL_REFERENCE,
                 absent(WARNING_SELECTOR, WARNING), f'focused({expected_return})', f'inView({expected_return})',
                 'peer.sessionReads === 4', 'peer.secondReturn', 'peer.currentReleased', 'peer.earlierReleased',
                 f'peer.updateCount === {updates}', 'peer.openedVersions.join(",") === "1,2"')
    wait(ui, final, 'second-return-owner')
    frame(ui, 'second-return', final)
    return outcome
