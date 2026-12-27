"""Observe the installed native first-use choice and Today without acting elsewhere."""

from contextlib import contextmanager
from dataclasses import dataclass
import hashlib
import os
from pathlib import Path
import pwd
import re
import signal
import stat
import subprocess
import time

from installed_webkit_bridge import WebKitBridge


SELECTOR = '--prepare-cv-inspection-workspace'
DIALOG_TITLE = 'Kareero · CV inspection records'
QUESTION = 'Use this new workspace for CV inspection records?'
CONTINUE = 'Continue to Today'
CREATE = 'Create workspace'
DESCRIPTIONS = (
    'Kareero will create a new workspace and an empty local store for application materials. This keeps the original records needed to check saved CVs later.',
    'If setup stops partway through, some folders or files may remain.',
    'You can choose whether to set up CV inspection records later. Page inspection is unavailable.',
    'Continue to Today skips this step. If Today creates a workspace first, you can’t add these original records to it later.',
)
CAMPAIGN_SHORTLIST_CHECKS = (
    'row-owner', 'content-ancestry', 'row-title', 'ranked-list', 'region',
    'goal-workspace', 'goal-heading-branch', 'selected-goal',
)
CAMPAIGN_DOCUMENT_CHECKS = (
    'document-count', 'document-native-role', 'document-visibility', 'document-lineage',
    'embedding-shape', 'embedding-visibility', 'embedding-process', 'embedding-frame-parent',
    'embedding-document-parent', 'embedding-pane-position', 'embedding-return-parent',
    'embedding-host-content', 'embedding-forward-content', 'embedding-pane-content',
    'embedding-children', 'embedding-focus', 'embedding-interaction',
    'embedding-layout-count', 'embedding-layout-role', 'embedding-layout-process',
    'embedding-layout-parent', 'embedding-layout-visibility', 'embedding-layout-content',
    'embedding-layout-children', 'embedding-layout-focus',
)
POST_DRAFT_TREE_REASONS = frozenset('campaign-draft-tree-' + item for item in (
    'acquisition', 'roots', 'traversal', 'forward-parent', 'embedding', 'attributes',
    'relations', 'selection', 'child-count', 'recheck-structure', 'recheck-focus',
    'recheck-state', 'recheck-content', 'recheck-relations', 'recheck-selection', 'root-change',
    'embedding-recheck', 'projection', 'ancestry', 'document',
)) | frozenset(f'campaign-draft-tree-attributes-{stage}-{field}'
               for stage in ('draft', 'review', 'save')
               for field in ('count', 'role', 'name', 'text', 'description', 'state'))
REASONS = frozenset({'account-paths', 'session-start', 'window-start', 'window-identity', 'dialog-window',
    'dialog-question', 'dialog-label', 'dialog-path', 'dialog-choices', 'dialog-focus', 'dialog-clipped',
    'dialog-changed', 'choice-focus', 'choice-input', 'pre-activation', 'supervisor', 'today-window',
    'today-content', 'today-tree', 'today-control', 'today-clipped', 'window-close', 'scope-retirement',
    'application-retirement', 'window-manager-retirement', 'accessibility-unavailable',
    'campaign-window', 'campaign-readiness', 'campaign-tree', 'campaign-keyboard',
    'campaign-focus', 'campaign-control', 'campaign-input', 'campaign-publication',
    'campaign-shortlist-ready', 'campaign-shortlist-identity', 'campaign-shortlist-activation',
    'campaign-shortlist-document-crossing',
    'campaign-picker-ready', 'campaign-picker-identity', 'campaign-picker-activation',
    'campaign-draft', 'campaign-file', 'campaign-comparison', 'campaign-setup', 'campaign-history'}
    | {f'campaign-{view}-{detail}' for view in ('shortlist', 'picker')
       for detail in ('choice', 'description', 'relation', 'caption-projection', 'enclosing-view')
       + CAMPAIGN_DOCUMENT_CHECKS}
    | {f'campaign-shortlist-{detail}' for detail in CAMPAIGN_SHORTLIST_CHECKS})
STATES = ('FOCUSED', 'FOCUSABLE', 'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'EDITABLE')
BUTTON_ROLES = ('push button', 'button')
LABEL_ROLES = ('label', 'static', 'heading')
WINDOW_ROLES = ('dialog', 'frame', 'window', 'alert')
FOCUS = {'FOCUSED', 'FOCUSABLE'}
MAX_NODES = 1200
MAX_TEXT = 14000


WINDOW_IDENTITY_GUARDS = frozenset({'principal', 'inventory', 'changed', 'foreground', 'geometry'})


class WindowFailure(Exception):
    def __init__(self, reason, *, identity_guard=None):
        self.reason = reason if reason in REASONS | POST_DRAFT_TREE_REASONS else 'window-identity'
        self.identity_guard = (identity_guard if reason == 'window-identity'
                               and identity_guard in WINDOW_IDENTITY_GUARDS else None)
        super().__init__(self.reason)


def require(condition, reason):
    if not condition:
        raise WindowFailure(reason)


def require_window(condition, guard):
    if not condition:
        raise WindowFailure('window-identity', identity_guard=guard)


@dataclass(frozen=True)
class AccountPaths:
    workspace: str
    configuration: str
    missing: tuple


@dataclass(frozen=True)
class DialogEvidence:
    identities: tuple
    focus: str
    focused_identity: object


def expected_paths(home, config_base, data_base):
    config = config_base / 'com.ejupilabs.kareero'
    workspace = data_base / 'com.ejupilabs.kareero'
    require(all(path.is_absolute() and path.resolve() == path for path in (home, config, data_base))
            and config != home and data_base != home and config.is_relative_to(home) and data_base.is_relative_to(home)
            and not config.is_relative_to(data_base) and not data_base.is_relative_to(config)
            and not os.path.lexists(workspace), 'account-paths')
    planned = set()
    for target in (config, data_base):
        for path in (target, *target.parents):
            if path == home:
                break
            planned.add(path)
    missing = []
    for path in sorted(planned):
        try:
            info = path.lstat()
        except FileNotFoundError:
            missing.append(str(path))
        else:
            require(stat.S_ISDIR(info.st_mode), 'account-paths')
    return AccountPaths(str(workspace), str(config), tuple(missing))


def account_paths():
    uid = os.geteuid()
    home = Path(pwd.getpwuid(uid).pw_dir)
    require(uid == os.getuid() != 0 and os.environ.get('HOME') == str(home), 'account-paths')
    return expected_paths(home, Path(os.environ.get('XDG_CONFIG_HOME') or home / '.config'),
                          Path(os.environ.get('XDG_DATA_HOME') or home / '.local/share'))


def in_view(node, viewport):
    rect = node['rect']
    if not rect or not {'VISIBLE', 'SHOWING'} <= node['states']:
        return False
    x, y, width, height = rect
    left, top, view_width, view_height = viewport
    return (width > 0 and height > 0 and left <= x and top <= y
            and x + width <= left + view_width and y + height <= top + view_height)


def exact(node, expected):
    return {value for value in (node['name'], node['text']) if value} == {expected}


def scoped_rows(rows, root, reason):
    index = {row['id']: row for row in rows}
    require(len(index) == len(rows) and root['id'] in index, reason)
    scope = []
    for row in rows:
        parent = row['id']
        seen = set()
        belongs = False
        while parent is not None:
            require(parent in index and parent not in seen and len(seen) <= 56, reason)
            seen.add(parent)
            belongs |= parent == root['id']
            parent = index[parent]['parent']
        if belongs:
            scope.append(row)
    return scope


def campaign_window_rows(rows, owner):
    # The complete acquisition owns the forward tree (including the verified
    # WebKit embedding). Keep the original application as the frame's
    # structural parent, even though its other children are not actionable.
    reason = 'campaign-tree'
    applications = [row for row in rows if row['role'] == 'application']
    windows = [row for row in rows if row['role'] in WINDOW_ROLES]
    require(len(applications) == len(windows) == 1, reason)
    application, frame = applications[0], windows[0]
    require(application['pid'] == owner and application['parent'] is None
            and application['native_role'] == 'application', reason)
    require(frame['pid'] == owner and frame['role'] == frame['native_role'] and frame['role'] in ('frame', 'window')
            and frame['name'] == 'Kareero' and {'VISIBLE', 'SHOWING'} <= frame['states']
            and frame['parent'] == frame['actual_parent'] == application['id'], reason)
    # scoped_rows validates every parent chain, including rows that will
    # otherwise be excluded. No competing or outside focus can vanish here.
    enclosed = scoped_rows(rows, frame, reason)
    allowed = {application['id'], *(row['id'] for row in enclosed)}
    require(all(row['id'] in allowed or 'FOCUSED' not in row['states'] for row in rows), reason)
    return [application, *enclosed]


def campaign_ancestry(projected):
    application, frame = projected[:2]
    return tuple((row['id'], row['pid'], row['native_role'], row['parent'], row['actual_parent'], row['position'])
                 for row in (application, frame))


def campaign_document_path(projected):
    reason = 'campaign-tree'
    documents = [row for row in projected if row['role'] in ('document web', 'document frame')]
    require(len(documents) <= 1, reason)
    if not documents:
        return None
    index = {row['id']: row for row in projected}
    document = documents[0]
    require(document['role'] == document['native_role'], reason)
    path = []
    node = document
    while node is not None:
        path.append((node['id'], node['pid'], node['native_role'], node['parent'], node['actual_parent'], node['position']))
        node = index[node['parent']] if node['parent'] is not None else None
    require(tuple(reversed(path[-2:])) == campaign_ancestry(projected), reason)
    return tuple(path)


def check_campaign_start_focus(projected):
    focused = [row for row in projected if 'FOCUSED' in row['states']]
    # A native focus chain may include the application, frame and document.
    # Two distinct content branches cannot both own the first keyboard input.
    if focused:
        leaf = focused[-1]
        require(all(row['role'] in ('application', 'frame', 'window', 'scroll pane', 'document web', 'document frame')
                    and leaf in scoped_rows(projected, row, 'campaign-tree') for row in focused[:-1]),
                'campaign-tree')


def one_exact(rows, expected, roles, reason):
    candidates = [row for row in rows if row['role'] in roles and expected in (row['name'], row['text'])]
    require(len(candidates) == 1 and exact(candidates[0], expected) and 'VISIBLE' in candidates[0]['states'], reason)
    return candidates[0]


def check_dialog(rows, viewport, paths, owner):
    windows = [row for row in rows if row['role'] in WINDOW_ROLES]
    require(len(windows) == 1 and windows[0]['role'] == 'dialog' and windows[0]['name'] == QUESTION
            and windows[0]['pid'] == owner and {'VISIBLE', 'SHOWING'} <= windows[0]['states'], 'dialog-question')
    native = windows[0]
    scope = scoped_rows(rows, native, 'dialog-question')
    require(all(row['pid'] == owner for row in scope), 'dialog-question')
    heading = one_exact(scope, QUESTION, LABEL_ROLES, 'dialog-question')
    require(in_view(heading, viewport), 'dialog-clipped')
    verified = [native, heading]
    # The native scroll area has separately visible labels even when its lower
    # content is outside the viewport. Read their full accessible text, and
    # insist on physical visibility for the heading and both action buttons.
    for description in DESCRIPTIONS:
        verified.append(one_exact(scope, description, LABEL_ROLES, 'dialog-label'))
    path_nodes = []
    fields = [('Workspace', paths.workspace), ('Configuration', paths.configuration)]
    if paths.missing:
        fields.append(('Additional private folders to create', '\n'.join(paths.missing)))
    else:
        require(not any('Additional private folders to create' in (row['name'], row['text'], row['description'])
                        for row in scope), 'dialog-path')
    for caption, value in fields:
        verified.append(one_exact(scope, caption, LABEL_ROLES, 'dialog-path'))
        labelled = [row for row in scope if row['role'] in LABEL_ROLES and row['description'] == caption]
        require(len(labelled) == 1 and exact(labelled[0], value) and 'VISIBLE' in labelled[0]['states']
                and 'EDITABLE' not in labelled[0]['states'], 'dialog-path')
        node = labelled[0]
        path_nodes.append(node)
        verified.append(node)
    buttons = [row for row in scope if row['role'] in BUTTON_ROLES]
    require(len(buttons) == 2, 'dialog-choices')
    choices = [one_exact(buttons, label, BUTTON_ROLES, 'dialog-choices') for label in (CONTINUE, CREATE)]
    require(all({'ENABLED', 'SENSITIVE', 'FOCUSABLE'} <= row['states'] for row in choices), 'dialog-choices')
    require(all(in_view(row, viewport) for row in choices), 'dialog-clipped')
    focused = [row for row in rows if FOCUS <= row['states']]
    require(len(focused) == 1 and focused[0] in scope and in_view(focused[0], viewport), 'dialog-focus')
    current = focused[0]
    require(current in choices or (current in path_nodes or current['role'] == 'scroll pane')
            and 'EDITABLE' not in current['states'], 'dialog-focus')
    return DialogEvidence(tuple(row['id'] for row in verified + choices),
                          current['name'] if current in choices else '', current['id'])


def choose(app, paths, create, before_activation, initial=None):
    observed = app.dialog(paths)
    require(initial is None or observed == initial, 'dialog-changed')
    initial = observed
    require(initial.focus == CONTINUE, 'dialog-focus')
    target = CREATE if create else CONTINUE

    def verified():
        current = app.dialog(paths)
        require(current.identities == initial.identities, 'dialog-changed')
        return current

    current = initial
    seen = {current.focused_identity}
    for _ in range(12):
        if current.focus == target:
            break
        app.key('Tab')
        time.sleep(0.18)
        current = verified()
        require(current.focused_identity not in seen, 'choice-focus')
        seen.add(current.focused_identity)
    require(current.focus == target, 'choice-focus')
    require(verified() == current, 'choice-focus')
    try:
        before_activation()
    except Exception:
        raise WindowFailure('pre-activation') from None
    require(verified() == current, 'choice-focus')
    app.key('space')
    return 'create-workspace' if create else 'continue-to-today'


def check_today(rows, viewport, owner):
    windows = [row for row in rows if row['role'] in WINDOW_ROLES]
    require(len(windows) == 1 and windows[0]['role'] in ('frame', 'window')
            and windows[0]['name'] == 'Kareero' and windows[0]['pid'] == owner, 'today-window')
    scope = scoped_rows(rows, windows[0], 'today-tree')
    verified = []
    for label, roles in (('Today', ('heading',)), ('Today', BUTTON_ROLES), ('Create a goal', BUTTON_ROLES),
                         ('No saved goals yet.', ('paragraph', 'label', 'static', 'text', 'section-text'))):
        node = one_exact(scope, label, roles, 'today-control')
        require(in_view(node, viewport), 'today-clipped')
        if roles == BUTTON_ROLES:
            require({'ENABLED', 'SENSITIVE', 'FOCUSABLE'} <= node['states'], 'today-control')
        verified.append(node)
    return verified


TODAY_CHECKING = 'Checking saved goals…'
TODAY_EMPTY = 'No saved goals yet.'
TODAY_STATE_ROLES = ('paragraph', 'label', 'static', 'text', 'section-text', 'status', 'status bar')
TODAY_CONFLICTING_ACTIONS = {
    'Try checking again', 'Find an earlier goal', 'Hide earlier goals',
    'Resume draft', 'Resume and check draft', 'Discard draft', 'Open goal',
}
TODAY_CONFLICTING_PREFIXES = (
    'Can’t check saved goals right now.', 'No recent goal was returned', 'Most recent goal',
    'Last confirmed in this session', 'Confirmed goal', 'Your draft is held while this app is open.',
    'Saving this goal…', 'This draft conflicts with a saved goal.', 'The save still needs checking.',
)


def today_binding(rows, control):
    index = {row['id']: row for row in rows}
    binding = []
    node = control
    while node is not None:
        binding.append(tuple(node[key] for key in ('id', 'pid', 'native_role', 'parent', 'actual_parent', 'position')))
        node = index[node['parent']] if node['parent'] is not None else None
    return tuple(binding)


def inspect_initial_today(projected, document):
    reason = 'campaign-tree'
    visible = [row for row in projected if 'VISIBLE' in row['states']]
    require(not any(
        any(value.startswith(TODAY_CONFLICTING_PREFIXES) for value in (row['name'], row['text']))
        or row['role'] in BUTTON_ROLES and (row['name'] in TODAY_CONFLICTING_ACTIONS
                                            or row['name'].startswith('Open goal, '))
        or row['role'] == 'heading' and exact(row, 'Create a goal')
        or 'EDITABLE' in row['states']
        for row in visible
    ), reason)
    headings = [row for row in visible if row['role'] == 'heading' and 'Today' in (row['name'], row['text'])]
    cues = [(row, text) for row in visible
            for text in {row['name'], row['text']} if text in (TODAY_CHECKING, TODAY_EMPTY)]
    require(len(headings) <= 1 and len(cues) <= 1, reason)
    if document is None:
        require(not headings and not cues, reason)
        return None, None, None
    page = next(row for row in projected if row['id'] == document[0][0])
    local = scoped_rows(projected, page, reason)
    heading = headings[0] if headings else None
    if heading is not None:
        require(heading in local and exact(heading, 'Today'), reason)
    if not cues:
        return heading, None, None
    cue, status = cues[0]
    require(heading is not None and cue in local and cue['role'] in TODAY_STATE_ROLES and exact(cue, status), reason)
    return heading, cue, status


def verify_initial_empty_today(projected, viewport, owner, document):
    heading, cue, status = inspect_initial_today(projected, document)
    require(status == TODAY_EMPTY, 'campaign-tree')
    page = next(row for row in projected if row['id'] == document[0][0])
    local = scoped_rows(projected, page, 'campaign-tree')
    verified = check_today(projected, viewport, owner)
    require({'VISIBLE', 'SHOWING'} <= page['states'] and 'EDITABLE' not in page['states']
            and all(row in local for row in verified), 'campaign-tree')
    title, nav, create, empty = verified
    require(title == heading and empty == cue, 'campaign-tree')
    bindings = tuple((today_binding(projected, row), row.get('label_ids', ())) for row in (title, nav, create, empty))
    return create, bindings


def command(*args, reason):
    try:
        reply = subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True, check=True, timeout=5)
        require(len(reply.stdout) <= 128 * 1024, reason)
        return reply.stdout.decode('utf-8')
    except (OSError, UnicodeError, subprocess.SubprocessError):
        raise WindowFailure(reason) from None


def proc_fields(pid):
    path = Path('/proc') / str(pid)
    fields = (path / 'stat').read_text().rsplit(')', 1)[1].split()
    return path.stat().st_uid, int(fields[1]), fields[19]


def belongs(pid, owner):
    for _ in range(32):
        if pid <= 1:
            return False
        uid, parent, _ = proc_fields(pid)
        if uid != os.geteuid():
            return False
        if pid == owner:
            return True
        pid = parent
    return False


def descendants(owner):
    found = set()
    for path in Path('/proc').iterdir():
        if path.name.isdecimal():
            try:
                pid = int(path.name)
                if belongs(pid, owner):
                    found.add((pid, proc_fields(pid)[2]))
            except (OSError, ValueError, IndexError):
                continue
    return found


def descendants_gone(observed):
    for pid, generation in observed:
        try:
            if proc_fields(pid)[2] == generation:
                return False
        except FileNotFoundError:
            continue
    return True


def group_gone(pid):
    try:
        os.killpg(pid, 0)
    except ProcessLookupError:
        return True
    except PermissionError:
        return False
    return False


def force_group(process):
    # The unreaped session leader reserves its numeric process-group ID.
    # After reaping it, only observe disappearance; never signal a group
    # that could have acquired the ID in the meantime.
    for sig in (signal.SIGTERM, signal.SIGKILL):
        if process.returncode is not None:
            break
        try:
            if not group_gone(process.pid):
                os.killpg(process.pid, sig)
            process.wait(timeout=3)
        except ProcessLookupError:
            pass
        except PermissionError:
            break
        except subprocess.TimeoutExpired:
            continue
        break
    if process.returncode is None:
        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            return False
    for _ in range(30):
        if group_gone(process.pid):
            return True
        time.sleep(0.1)
    return group_gone(process.pid)


def reading_role(role, child_count):
    # WebKit can expose a plain text paragraph as an anonymous leaf section.
    return 'section-text' if role == 'section' and child_count == 0 else role


def accessible_rows(owner, *, today=False, interactive=False, interactive_diagnostics=False, inverse_labels=False,
                    empty_readiness=False):
    import pyatspi as at
    from gi.repository import GLib
    errors = (GLib.Error, RuntimeError, AttributeError, NotImplementedError, ValueError, OSError, IndexError)
    reason = 'today-tree' if today else 'accessibility-unavailable'
    default_reason = reason
    require(not inverse_labels or interactive, reason)
    require(not empty_readiness or today and not interactive, reason)

    def diagnostic(stage):
        return 'campaign-draft-tree-' + stage if interactive_diagnostics else default_reason
    def attribute(field):
        stage = 'draft' if interactive_diagnostics is True else interactive_diagnostics
        if stage in ('draft', 'review', 'save'):
            return diagnostic(f'attributes-{stage}-{field}')
        return diagnostic('attributes')

    records, seen = [], set()

    def read_text(node):
        try:
            text = node.queryText()
            count = text.characterCount
        except errors:
            return ''
        require(0 <= count <= MAX_TEXT, reason)
        return text.getText(0, count)

    def states(node):
        state = node.getState()
        names = STATES + ('ACTIVE', 'CHECKED', 'SELECTED', 'DEFUNCT') if interactive else STATES
        return {flag for flag in names if state.contains(getattr(at, 'STATE_' + flag))}

    def related(node, relation_type):
        if not interactive:
            return ()
        targets = []
        for relation in node.getRelationSet():
            if relation.getRelationType() != relation_type:
                continue
            count = relation.getNTargets()
            require(0 < count <= 12, reason)
            targets.extend(relation.getTarget(index) for index in range(count))
        require(len(set(targets)) == len(targets) and all(target is not None for target in targets), reason)
        return tuple(targets)

    def selected_names(node, depth=0):
        require(depth <= 4, reason)
        selected = set()
        if 'SELECTED' in states(node):
            value = node.name or read_text(node)
            if value:
                selected.add(value)
        try:
            selection = node.querySelection()
            count = selection.nSelectedChildren
        except errors:
            count = 0
        require(0 <= count <= 12, reason)
        for index in range(count):
            child = selection.getSelectedChild(index)
            require(child is not None and belongs(child.get_process_id(), owner), reason)
            child.clear_cache()
            value = child.name or read_text(child)
            require(isinstance(value, str) and 0 < len(value) <= MAX_TEXT, reason)
            selected.add(value)
        if depth < 4:
            require(0 <= node.childCount <= 40, reason)
            for index in range(node.childCount):
                selected.update(selected_names(node.getChildAtIndex(index), depth + 1))
        return selected

    def roots():
        desktop.clear_cache()
        require(0 <= desktop.childCount <= MAX_NODES, reason)
        return [(index, root) for index in range(desktop.childCount)
                for root in (desktop.getChildAtIndex(index),) if belongs(root.get_process_id(), owner)]

    def walk(node, parent, position, depth):
        nonlocal reason
        reason = diagnostic('traversal')
        require(node is not None and node not in seen and len(records) < MAX_NODES and depth <= 55, reason)
        pid = node.get_process_id()
        require_window(belongs(pid, owner), 'principal')
        seen.add(node)
        node.clear_cache()
        reason = diagnostic('forward-parent')
        actual_parent = node.get_parent()
        if parent is None:
            require(actual_parent == desktop, reason)
        elif actual_parent != parent:
            require(bridge is not None, reason)
            reason = diagnostic('embedding')
            bridge.observe(node, parent, actual_parent, position)
        reason = attribute('count')
        child_count = node.childCount
        require(0 <= child_count <= MAX_NODES, reason)
        reason = attribute('role')
        role = node.getRoleName()
        reason = attribute('name')
        name = node.name or ''
        require(isinstance(name, str) and len(name) <= MAX_TEXT, reason)
        reason = attribute('text')
        text = read_text(node) if not empty_readiness or role in ('paragraph', 'text', 'static', 'heading', 'status bar', 'section') else ''
        require(isinstance(text, str) and len(text) <= MAX_TEXT, reason)
        reason = attribute('description')
        description = (node.description or '') if not empty_readiness else ''
        require(isinstance(description, str) and len(description) <= MAX_TEXT, reason)
        bounds = None
        if not empty_readiness:
            try:
                rect = node.queryComponent().getExtents(at.DESKTOP_COORDS)
                bounds = (rect.x, rect.y, rect.width, rect.height)
            except errors:
                pass
        reason = attribute('state')
        row = dict(id=node, parent=parent, actual_parent=actual_parent, position=position, pid=pid,
                   role=reading_role(role, child_count), native_role=role, child_count=child_count,
                   name=name, text=text, description=description, states=states(node), rect=bounds)
        if interactive:
            reason = diagnostic('relations')
            row['label_ids'] = related(node, at.RELATION_LABELLED_BY)
            if inverse_labels:
                row['label_for_ids'] = related(node, at.RELATION_LABEL_FOR)
                row['description_for_ids'] = related(node, at.RELATION_DESCRIPTION_FOR)
            row['description_ids'] = related(node, at.RELATION_DESCRIBED_BY)
            if role == 'combo box':
                reason = diagnostic('selection')
                row['selection'] = selected_names(node)
        records.append(row)
        if empty_readiness and role in ('push button', 'button', 'entry', 'combo box', 'check box', 'link'):
            return
        for index in range(child_count):
            reason = diagnostic('traversal')
            walk(node.getChildAtIndex(index), node, index, depth + 1)
        reason = diagnostic('child-count')
        require(node.childCount == child_count, reason)

    try:
        reason = diagnostic('roots')
        desktop = at.Registry.getDesktop(0)
        bridge = WebKitBridge(owner, at) if today else None
        initial_roots = roots()
        for position, root in initial_roots:
            walk(root, None, position, 0)
        for row in records:
            reason = diagnostic('recheck-structure')
            node = row['id']
            node.clear_cache()
            actual_parent = node.get_parent()
            forward_parent = desktop if row['parent'] is None else row['parent']
            require(node.get_process_id() == row['pid'] and node.getRoleName() == row['native_role']
                    and node.childCount == row['child_count'] and actual_parent == row['actual_parent']
                    and forward_parent.getChildAtIndex(row['position']) == node, reason)
            reason = diagnostic('recheck-focus')
            require(states(node) & FOCUS == row['states'] & FOCUS, reason)
            if interactive:
                reason = diagnostic('recheck-state')
                require('DEFUNCT' not in row['states'] and states(node) == row['states'], reason)
                reason = diagnostic('recheck-content')
                require((node.name or '') == row['name'] and read_text(node) == row['text']
                        and (node.description or '') == row['description'], reason)
                reason = diagnostic('recheck-relations')
                require(related(node, at.RELATION_LABELLED_BY) == row['label_ids']
                        and (not inverse_labels or
                             related(node, at.RELATION_LABEL_FOR) == row['label_for_ids'] and
                             related(node, at.RELATION_DESCRIPTION_FOR) == row['description_for_ids'])
                        and related(node, at.RELATION_DESCRIBED_BY) == row['description_ids'], reason)
                if 'selection' in row:
                    reason = diagnostic('recheck-selection')
                    require(selected_names(node) == row['selection'], reason)
        reason = diagnostic('root-change')
        require(roots() == initial_roots, reason)
        if bridge is not None:
            reason = diagnostic('embedding-recheck')
            bridge.verify(seen)
        return records
    except errors:
        raise WindowFailure(reason) from None


def file_witness(path):
    info = path.stat()
    return (info.st_dev, info.st_ino, info.st_uid, info.st_mode, info.st_size, info.st_mtime_ns, info.st_ctime_ns)


def file_digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def window_rows():
    try:
        reply = subprocess.run(['wmctrl', '-lp'], stdin=subprocess.DEVNULL, capture_output=True, timeout=4)
        if reply.returncode == 1 and not reply.stdout and b'Cannot get client list properties' in reply.stderr:
            return []
        require_window(reply.returncode == 0 and len(reply.stdout) <= 65536, 'inventory')
        rows = [line.split(None, 4) for line in reply.stdout.decode('utf-8').splitlines()]
        require_window(all(len(row) == 5 and re.fullmatch(r'0x[0-9a-fA-F]+', row[0]) and row[2].isdecimal()
                           for row in rows) and len({row[0] for row in rows}) == len(rows), 'inventory')
        return [(row[0], int(row[2]), row[4]) for row in rows]
    except (OSError, UnicodeError, subprocess.SubprocessError):
        raise WindowFailure('window-identity', identity_guard='inventory') from None


class Window:
    def __init__(self, process, generation, launcher, image, digest, witness, sample):
        self.process, self.generation, self.launcher, self.image = process, generation, launcher, image
        self.digest, self.witness, self.sample = digest, witness, sample
        self.observed = set()
        self.window = self.title = None
        self.campaign_ancestry = None
        self.campaign_document_ancestry = None
        self.campaign_initial_today = None
        self.closed = False

    def installed(self):
        require_window(self.launcher.resolve(strict=True) == self.image and file_witness(self.image) == self.witness,
                       'principal')

    def identity(self):
        pid = self.process.pid
        proc = Path('/proc') / str(pid)
        self.installed()
        require_window(self.process.poll() is None and proc_fields(pid)[0::2] == (os.geteuid(), self.generation)
                       and (proc / 'exe').resolve(strict=True) == self.image
                       and file_witness(proc / 'exe') == self.witness, 'principal')

    def owned_windows(self):
        self.sample()
        self.identity()
        self.observed.update(descendants(self.process.pid))
        owned = []
        for row in window_rows():
            if row[1] > 1 and belongs(row[1], self.process.pid):
                owned.append(row)
            elif row[2] in (DIALOG_TITLE, 'Kareero'):
                raise WindowFailure('window-identity', identity_guard='principal')
        return owned

    def foreground(self, waiting=False):
        try:
            value = command('xdotool', 'getactivewindow', reason='window-identity').strip()
        except WindowFailure as error:
            if waiting:
                return False
            if error.reason == 'window-identity':
                raise WindowFailure('window-identity', identity_guard='foreground') from None
            raise
        return value.isdecimal() and int(value) == int(self.window, 16)

    def active(self):
        require_window(self.owned_windows() == [(self.window, self.process.pid, self.title)], 'changed')
        require_window(self.foreground(), 'foreground')

    def viewport(self):
        try:
            info = command('xwininfo', '-id', self.window, reason='window-identity')
        except WindowFailure as error:
            if error.reason == 'window-identity':
                raise WindowFailure('window-identity', identity_guard='geometry') from None
            raise
        matches = [re.search(pattern, info) for pattern in (r'Absolute upper-left X:\s+(-?\d+)',
                   r'Absolute upper-left Y:\s+(-?\d+)', r'Width:\s+(\d+)', r'Height:\s+(\d+)')]
        require_window(all(matches), 'geometry')
        result = tuple(int(match[1]) for match in matches)
        require_window(result[2] > 0 and result[3] > 0, 'geometry')
        return result

    def snapshot(self, *, today=False, interactive=False, interactive_diagnostics=False, inverse_labels=False,
                 empty_readiness=False):
        self.active()
        if empty_readiness:
            require(today and not interactive and not interactive_diagnostics and not inverse_labels, 'campaign-tree')
            rows = accessible_rows(self.process.pid, today=True, empty_readiness=True)
        elif interactive_diagnostics or inverse_labels:
            options = {}
            if interactive_diagnostics:
                options['interactive_diagnostics'] = interactive_diagnostics
            if inverse_labels:
                options['inverse_labels'] = True
            rows = accessible_rows(self.process.pid, today=today, interactive=interactive, **options)
        else:
            rows = (accessible_rows(self.process.pid, today=today, interactive=True) if interactive
                    else accessible_rows(self.process.pid, today=today))
        viewport = self.viewport()
        self.active()
        return rows, viewport

    def dialog(self, paths):
        rows, viewport = self.snapshot()
        return check_dialog(rows, viewport, paths, self.process.pid)

    def ready_dialog(self, paths):
        deadline = time.monotonic() + 30
        reason = 'dialog-window'
        while time.monotonic() < deadline:
            owned = self.owned_windows()
            if owned:
                require(len(owned) == 1 and owned[0][1:] == (self.process.pid, DIALOG_TITLE), 'dialog-window')
                require(self.window is None or self.window == owned[0][0], 'dialog-window')
                self.window, _, self.title = owned[0]
                try:
                    evidence = self.dialog(paths) if self.foreground(waiting=True) else None
                except WindowFailure as error:
                    if error.reason == 'window-identity':
                        raise
                    reason = error.reason
                else:
                    if evidence is not None:
                        require(evidence.focus == CONTINUE, 'dialog-focus')
                        return evidence
            time.sleep(0.15)
        raise WindowFailure(reason)

    def key(self, key):
        require(key in ('Tab', 'space', 'Alt+F4'), 'choice-input')
        self.active()
        command('xdotool', 'key', '--clearmodifiers', key, reason='window-close' if key == 'Alt+F4' else 'choice-input')

    def today(self):
        original = self.window
        today_id = None
        reason = 'today-window'
        deadline = time.monotonic() + 35
        while time.monotonic() < deadline:
            owned = self.owned_windows()
            require(all(pid == self.process.pid and ((title == DIALOG_TITLE and xid == original)
                        or (title == 'Kareero' and xid != original)) for xid, pid, title in owned), 'today-window')
            require(len(owned) <= 2 and sum(row[2] == 'Kareero' for row in owned) <= 1, 'today-window')
            for xid, _, title in owned:
                if title == 'Kareero':
                    require(today_id is None or today_id == xid, 'today-window')
                    today_id = xid
            if len(owned) == 1 and owned[0][2] == 'Kareero':
                self.window, _, self.title = owned[0]
                if self.foreground(waiting=True):
                    rows = []
                    try:
                        rows, viewport = self.snapshot(today=True)
                        check_today(rows, viewport, self.process.pid)
                        return
                    except WindowFailure as error:
                        if error.reason == 'window-identity':
                            raise
                        if any(row['role'] == 'dialog' for row in rows):
                            raise WindowFailure('today-window') from None
                        reason = error.reason
            time.sleep(0.15)
        raise WindowFailure(reason)

    def ready_empty_campaign_today(self):
        deadline = time.monotonic() + 35
        pinned_frame = pinned_document = pinned_heading = None
        observed_cue = False
        while time.monotonic() < deadline:
            owned = self.owned_windows()
            require_window(pinned_frame is None or bool(owned), 'changed')
            if owned:
                require_window(len(owned) == 1 and owned[0][1:] == (self.process.pid, 'Kareero') and
                               (self.window is None or self.window == owned[0][0]), 'changed')
                self.window, _, self.title = owned[0]
                foreground = self.foreground(waiting=True)
                require_window(pinned_frame is None or foreground, 'foreground')
                if foreground:
                    try:
                        rows, _ = self.snapshot(today=True, empty_readiness=True)
                    except WindowFailure as error:
                        if error.reason == 'window-identity':
                            raise
                        raise WindowFailure('campaign-tree') from None
                    require(time.monotonic() < deadline, 'campaign-readiness')
                    if rows:
                        projected = campaign_window_rows(rows, self.process.pid)
                        frame = campaign_ancestry(projected)
                        require(pinned_frame is None or pinned_frame == frame, 'campaign-tree')
                        pinned_frame = frame
                        document = campaign_document_path(projected)
                        require(pinned_document is None or pinned_document == document, 'campaign-tree')
                        pinned_document = document
                        heading, cue, status = inspect_initial_today(projected, document)
                        heading_binding = today_binding(projected, heading) if heading else None
                        require(pinned_heading is None or pinned_heading == heading_binding, 'campaign-tree')
                        pinned_heading = heading_binding
                        require(not observed_cue or status is not None, 'campaign-tree')
                        observed_cue = status is not None
                        if status == TODAY_EMPTY:
                            try:
                                complete, viewport = self.snapshot(today=True, interactive=True)
                            except WindowFailure as error:
                                if error.reason == 'window-identity':
                                    raise
                                raise WindowFailure('campaign-tree') from None
                            require(time.monotonic() < deadline, 'campaign-readiness')
                            complete = campaign_window_rows(complete, self.process.pid)
                            require(campaign_ancestry(complete) == pinned_frame
                                    and campaign_document_path(complete) == pinned_document, 'campaign-tree')
                            check_campaign_start_focus(complete)
                            _, bindings = verify_initial_empty_today(complete, viewport, self.process.pid, document)
                            require(bindings[0][0] == pinned_heading
                                    and bindings[-1][0] == today_binding(projected, cue), 'campaign-tree')
                            require(time.monotonic() < deadline, 'campaign-readiness')
                            self.campaign_ancestry = pinned_frame
                            self.campaign_document_ancestry = pinned_document
                            self.campaign_initial_today = bindings
                            return
                    else:
                        require(pinned_frame is None, 'campaign-tree')
            time.sleep(.15)
        raise WindowFailure('campaign-readiness')

    def ready_ordinary(self, *, empty_today=False):
        if empty_today:
            Window.ready_empty_campaign_today(self)
            return
        deadline = time.monotonic() + 35
        reason = 'campaign-readiness'
        while time.monotonic() < deadline:
            owned = self.owned_windows()
            pinned = empty_today and getattr(self, 'campaign_ancestry', None) is not None
            require(not pinned or bool(owned), 'window-identity')
            if owned:
                require(len(owned) == 1 and owned[0][1:] == (self.process.pid, 'Kareero') and
                        (self.window is None or self.window == owned[0][0]), 'window-identity')
                self.window, _, self.title = owned[0]
                foreground = self.foreground(waiting=True)
                require(not pinned or foreground, 'window-identity')
                if foreground:
                    try:
                        rows, viewport = self.snapshot(today=True, interactive=True)
                    except WindowFailure as error:
                        if error.reason == 'window-identity':
                            raise
                        require(not pinned, 'campaign-tree')
                        reason = 'campaign-tree'
                    else:
                        if not rows:
                            require(not pinned, 'campaign-tree')
                            reason = 'campaign-readiness'
                            time.sleep(0.15)
                            continue
                        complete = campaign_window_rows(rows, self.process.pid)
                        current = campaign_ancestry(complete)
                        former = getattr(self, 'campaign_ancestry', None)
                        require(former is None or current == former, 'campaign-tree')
                        if empty_today:
                            self.campaign_ancestry = current
                            document = campaign_document_path(complete)
                            previous_document = getattr(self, 'campaign_document_ancestry', None)
                            require(previous_document is None or document == previous_document, 'campaign-tree')
                            self.campaign_document_ancestry = document
                            check_campaign_start_focus(complete)
                            if document is None:
                                reason = 'campaign-readiness'
                                time.sleep(0.15)
                                continue
                        try:
                            if empty_today:
                                verified = check_today(complete, viewport, self.process.pid)
                                page = next(row for row in complete if row['id'] == document[0][0])
                                page_rows = scoped_rows(complete, page, 'campaign-tree')
                                require({'VISIBLE', 'SHOWING'} <= page['states'] and 'EDITABLE' not in page['states']
                                        and all(row in page_rows for row in verified),
                                        'campaign-tree')
                            else:
                                title = one_exact(complete, 'Today', ('heading',), 'campaign-readiness')
                                require(in_view(title, viewport), 'campaign-readiness')
                        except WindowFailure as error:
                            if empty_today and error.reason not in ('today-control', 'today-clipped'):
                                raise
                            reason = error.reason if empty_today else 'campaign-readiness'
                        else:
                            self.campaign_ancestry = current
                            return
            time.sleep(0.15)
        raise WindowFailure(reason)

    def close(self):
        self.key('Alt+F4')
        deadline = time.monotonic() + 20
        while self.process.poll() is None and time.monotonic() < deadline:
            self.sample()
            self.observed.update(descendants(self.process.pid))
            time.sleep(0.1)
        require(self.process.poll() == 0, 'window-close')
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline:
            self.sample()
            if group_gone(self.process.pid) and descendants_gone(self.observed):
                break
            time.sleep(0.1)
        require(group_gone(self.process.pid) and descendants_gone(self.observed)
                and all(row[0] != self.window for row in window_rows()), 'window-close')
        self.installed()
        require(file_digest(self.image) == self.digest, 'window-identity')
        self.closed = True


class Desktop:
    def __init__(self, launcher, digest, sample):
        self.launcher, self.digest = launcher, digest
        self.image = launcher.resolve(strict=True)
        self.witness = file_witness(self.image)
        require_window(stat.S_ISREG(self.witness[3]) and re.fullmatch(r'[a-f0-9]{64}', digest)
                       and file_digest(self.image) == digest, 'principal')
        self.sample = sample
        self.manager = None

    def __enter__(self):
        try:
            require(re.fullmatch(r':[0-9]+', os.environ.get('DISPLAY', ''))
                    and Path(os.environ['XAUTHORITY']).is_file() and bool(os.environ.get('DBUS_SESSION_BUS_ADDRESS')),
                    'session-start')
            command('dbus-update-activation-environment', 'DISPLAY', 'XAUTHORITY', reason='session-start')
            keys = command('gsettings', 'list-keys', 'org.gnome.desktop.interface', reason='session-start')
            if 'toolkit-accessibility' in keys.splitlines():
                command('gsettings', 'set', 'org.gnome.desktop.interface', 'toolkit-accessibility', 'true', reason='session-start')
            command('gdbus', 'call', '--session', '--dest', 'org.a11y.Bus', '--object-path', '/org/a11y/bus',
                    '--method', 'org.a11y.Bus.GetAddress', reason='accessibility-unavailable')
            self.manager = subprocess.Popen(['openbox'], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                            stderr=subprocess.DEVNULL, start_new_session=True)
            for _ in range(60):
                self.sample()
                require(self.manager.poll() is None, 'session-start')
                if subprocess.run(['wmctrl', '-m'], capture_output=True, timeout=3).returncode == 0:
                    require(not window_rows(), 'session-start')
                    return self
                time.sleep(0.1)
            raise WindowFailure('session-start')
        except Exception:
            if self.manager and not force_group(self.manager):
                raise WindowFailure('window-manager-retirement') from None
            raise

    def __exit__(self, exc_type, exc_value, traceback):
        if self.manager and not force_group(self.manager):
            raise WindowFailure('window-manager-retirement')

    @contextmanager
    def launch(self, prepare_workspace=True):
        require_window(self.launcher.resolve(strict=True) == self.image and file_witness(self.image) == self.witness,
                       'principal')
        self.sample()
        require(type(prepare_workspace) is bool, 'window-identity')
        arguments = [self.launcher, SELECTOR] if prepare_workspace else [self.launcher]
        process = subprocess.Popen(arguments, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                   stderr=subprocess.DEVNULL, start_new_session=True)
        app = None
        try:
            app = Window(process, proc_fields(process.pid)[2], self.launcher, self.image, self.digest, self.witness, self.sample)
            yield app
            require(app.closed, 'window-close')
        finally:
            if not app or not app.closed:
                if not force_group(process):
                    raise WindowFailure('application-retirement')


def visit(launcher: Path, digest: str, create: bool, before_activation, sample):
    def supervised():
        try:
            sample()
        except Exception:
            raise WindowFailure('supervisor') from None

    try:
        paths = account_paths()
        with Desktop(launcher, digest, supervised) as desktop, desktop.launch() as app:
            initial = app.ready_dialog(paths)
            choice = choose(app, paths, create, before_activation, initial=initial)
            app.today()
            app.close()
        return ('dialog-verified', 'initial-focus', choice, 'today-ready', 'window-closed')
    except WindowFailure:
        raise
    except Exception:
        raise WindowFailure('window-identity') from None
