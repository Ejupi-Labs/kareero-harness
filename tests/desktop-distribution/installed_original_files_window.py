"""Find the two original files through the installed Campaign packet."""

from contextlib import contextmanager
from dataclasses import dataclass
import re
import time

import installed_campaign_cv_window as cv
import installed_word_copy_window as word
from installed_workspace_window import WindowFailure, in_view


PREPARE_STEPS = ('original-publication', 'original-cv-reviewed', 'original-cv-saved',
                 'original-cv-found', 'original-cv-chosen', 'original-letter-reviewed',
                 'original-letter-saved', 'original-letter-found')
REOPEN_STEPS = ('reopened-publication', 'reopened-cv-read', 'reopened-cv-found',
                'reopened-cv-chosen', 'reopened-letter-read', 'reopened-letter-found')
FAILURES = frozenset((*PREPARE_STEPS, *REOPEN_STEPS, 'original-expired'))
FIND = 'Find this file in my packet'
HINT = 'Finding this file leaves the choice of documents to you.'
GUIDANCE = 'This is the saved version. You decide whether to include it.'
SAVE = 'Save this document'
CONTROL = 'campaign-control'
CV = cv.FILENAME
LETTER = 'Cover letter.docx'


@dataclass(frozen=True)
class Observed:
    operation: str
    version: str
    filename: str
    digest: str


class OriginalFailure(WindowFailure):
    def __init__(self, step):
        self.reason = step if step in FAILURES else 'window-identity'
        self.identity_guard = None
        Exception.__init__(self, self.reason)


def current(valid_until):
    if not time.time() < valid_until:
        raise OriginalFailure('original-expired')


@contextmanager
def stage(journey, step, valid_until):
    current(valid_until)
    try:
        yield
    except OriginalFailure:
        raise
    except WindowFailure:
        raise OriginalFailure(step) from None
    current(valid_until)
    journey.mark(step)


def require(condition):
    cv.require(condition, CONTROL)


def action(tree, rows, label):
    control = cv.unique(cv.named_buttons(tree, label), CONTROL)
    require(control in rows and control['native_role'] in cv.BUTTON_ROLES
            and word.READY <= control['states'] and 'DEFUNCT' not in control['states'])
    return control


def activate(journey, label, selector, valid_until, *, reverse=False):
    first, _ = journey.snapshot()
    binding = cv.control_binding(first, selector(first))

    def pinned(tree):
        control = selector(tree)
        require(cv.control_binding(tree, control) == binding)
        return [control]

    def witness(tree, control, view):
        current(valid_until)
        return True

    journey.activate(label, selector=pinned, verified=True, witness=witness, reverse=reverse)


def packet(journey, scope):
    publication = scope['publication']
    require(publication['sourceUrl'] == cv.SOURCE_URL and publication['title'] == cv.ROLE)
    cv.open_goal(journey)
    journey.retain_document()
    journey.read('Campaign shortlist', roles={'heading'}, reason='campaign-shortlist-ready')
    cv.activate_publication(journey, 'Prepare application',
                            f'{cv.GOAL} · Employer unknown · {cv.SOURCE_URL}', shortlist=True)
    journey.read('Campaign document packet', roles={'heading'}, reason='campaign-picker-ready')
    journey.read('Current eligible assessment.', reason='campaign-picker-ready')
    cv.activate_publication(journey, 'Review documents for this vacancy',
                            f'{cv.ROLE} · greenhouse / synthetic / 42')
    journey.read('Prepare documents', roles={'heading'}, reason='campaign-picker-activation')


def caption(file):
    return file.filename + ' · ' + ('CV' if file.filename == CV else 'Cover letter')


def history_choice(tree, file):
    _, rows = cv.scoped_after(tree, 'Saved drafts and documents', CONTROL)
    expected = f'{caption(file)} · Version {file.version}'
    button = action(tree, rows, 'Open ' + expected)
    parent = cv.index_nodes(tree)[button['parent']]
    require(parent in rows and parent['native_role'] == 'paragraph' and cv.visible_readonly(parent)
            and button['actual_parent'] == parent['id'] and parent['pid'] == button['pid'])
    children = cv.children(tree, parent)
    require([node for node in children if node['native_role'] in cv.BUTTON_ROLES] == [button])
    words = [node for node in children if node['role'] in cv.VALUES and cv.values(node)
             and tree.index(node) < tree.index(button)]
    require(len(words) <= 1 and all(cv.visible_readonly(node) and node['parent'] == node['actual_parent']
                                   == parent['id'] and word.caption_words(node) == {expected} for node in words))
    require(parent['name'] in ('', expected) and parent['text'].strip() in
            ('', '\ufffc', '\ufffc\ufffc', '\ufffc \ufffc', expected, expected + ' \ufffc') and
            (words or expected in parent['text'] or parent['name'] == expected))
    return parent, button


def review(tree, inputs, filename, *, saved=False):
    title, rows = cv.scoped_after(tree, 'Saved document' if saved else 'Review draft text', CONTROL)
    kind = 'CV' if filename == CV else 'Cover letter'
    label = f'{filename} · {kind} · '
    digest, text = cv.pattern_leaf(tree, re.compile(re.escape(label) + '[0-9a-f]{64}'), CONTROL, within=rows)
    identity, operation = cv.pattern_leaf(tree, re.compile('Review ID: ' + cv.ID), CONTROL, within=rows)

    def leaf(value):
        return cv.leaf_projection(tree, value, CONTROL, within=rows)

    ordered = [title, leaf(f'{cv.ROLE} · greenhouse / synthetic / 42'),
               leaf('Document language: en. Selected text is not translated.'), digest,
               leaf(cv.ROLE), leaf('Verified opportunity')]
    require(len(inputs.facts) == 2)
    for fact in inputs.facts:
        ordered.extend((leaf(fact['contribution']),
                        leaf(f"Confirmed fact · {fact['source']} · Revision {fact['revision']}")))
    ordered.append(identity)
    version = ''
    if saved:
        suffix = ' · ' + CV if filename == CV else ''
        row, value = cv.pattern_leaf(tree, re.compile('Saved version: ' + cv.ID + re.escape(suffix)),
                                     CONTROL, within=rows)
        version = value.removeprefix('Saved version: ').removesuffix(suffix)
        ordered.append(row)
        if filename == CV:
            ordered.append(action(tree, rows, cv.action_label('Inspect exported CV', version)))
        ordered.extend((leaf(HINT), action(tree, rows, FIND)))
        require(not cv.named_buttons(tree, SAVE))
    else:
        ordered.append(action(tree, rows, SAVE))
        require(not cv.named_buttons(tree, FIND))
    positions = [tree.index(node) for node in ordered]
    require(positions == sorted(set(positions)) and all(cv.visible_readonly(node) for node in ordered))
    return Observed(operation.removeprefix('Review ID: '), version, filename, text.removeprefix(label)), ordered


def selected_form(tree, inputs, filename):
    language = cv.unique(cv.named_input(tree, cv.LANGUAGE, cv.ENTRIES), CONTROL)
    kind = cv.unique(cv.named_input(tree, 'Document type', cv.SELECTS), CONTROL)
    require(language['text'] == 'en' and cv.observed_option(tree, kind, 'CV variant' if filename == CV else 'Cover letter'))
    boxes = [cv.unique(cv.named_input(tree, f"{fact['contribution']} · Source: {fact['source']}",
                                      cv.CHECKBOXES), CONTROL) for fact in inputs.facts]
    require(len(boxes) == 2 and all('CHECKED' in box['states'] for box in boxes))
    button = action(tree, tree, 'Review draft text')
    fields = [language, kind, *boxes, button]
    for node in fields:
        cv.form_context(tree, node, cv.MATERIAL_FORM)
    positions = [tree.index(node) for node in fields]
    require(positions == sorted(set(positions)))
    return button


def read_review(journey, inputs, filename, expected=None, *, saved=False):
    heading = 'Saved document' if saved else 'Review draft text'

    def ready(tree):
        if word.has(tree, heading, {'heading'}):
            return review(tree, inputs, filename, saved=saved)
        return None

    tree, view, (observed, _) = word.wait(journey, ready, 'original')
    if expected is not None:
        require((observed.operation, observed.filename, observed.digest) ==
                (expected.operation, expected.filename, expected.digest))
        require(not expected.version or expected.version == observed.version)

    def groups(tree):
        actual, nodes = review(tree, inputs, filename, saved=saved)
        require(actual == observed)
        return [[node] for node in nodes]

    journey.scan(groups, CONTROL, first=(tree, view), settle_last=True)
    return observed, lambda tree: groups(tree)[-1][0]


def create(journey, inputs, filename, valid_until):
    journey.text(cv.LANGUAGE, 'en', heading=cv.MATERIAL_FORM)
    if filename == CV:
        journey.select_last('Document type', 'CV variant', heading=cv.MATERIAL_FORM)
    for fact in inputs.facts:
        journey.check_fact(f"{fact['contribution']} · Source: {fact['source']}")
    activate(journey, 'Review draft text', lambda tree: selected_form(tree, inputs, filename), valid_until)
    return read_review(journey, inputs, filename)


def open_original(journey, file, valid_until):
    def groups(tree):
        parent, button = history_choice(tree, file)
        return [[parent, button]]

    journey.scan(groups, CONTROL, settle_last=True)
    activate(journey, 'Open ' + caption(file) + ' · Version ' + file.version,
             lambda tree: history_choice(tree, file)[1], valid_until)


def letter_choice(tree, scope, file):
    # The stock single-file reader rejects any other checked file. Here the
    # already checked CV must survive, with its own independently bound role.
    filename = LETTER + ' · DOCX'
    version = 'Version ' + file.version
    text = filename + ' ' + version
    box = cv.unique([row for row in scope if row['native_role'] in cv.CHECKBOXES
                     and ' '.join(row['name'].split()) == text], CONTROL)
    require(word.READY <= box['states'] and not {'CHECKED', 'DEFUNCT', 'INDETERMINATE'} & box['states'])
    label_id = cv.unique(box['label_ids'], CONTROL)
    index = cv.index_nodes(tree)
    label = index.get(label_id)
    require(label in scope and label['parent'] == label['actual_parent'] == box['actual_parent'] == box['parent']
            and label['label_for_ids'] == (box['id'],) and not label['description_for_ids'])
    require(not any((row != label and box['id'] in row['label_for_ids']) or
                    (row != box and label_id in row['label_ids']) or label_id in row['description_ids']
                    for row in tree))
    parts = [row for row in cv.children(tree, label) if cv.values(row)]
    projection = [word.caption_words(row) for row in parts]
    words = word.caption_words(label)
    require((words == {text} and not parts) or
            (words in (set(), {text}) and projection in ([{text}], [{filename}, {version}])))
    for row in (label, *parts):
        require(row['role'] in cv.VALUES and cv.visible_readonly(row) and row['pid'] == box['pid']
                and row['parent'] == row['actual_parent']
                and not any('EDITABLE' in index[key]['states'] for key in cv.ancestors(index, row)))
    require(not any(row not in (label, *parts) and row['role'] in cv.VALUES
                    and word.caption_words(row) in ({version}, {text}) for row in scope))
    return box


def confirm_choices(rows):
    # The stock tree omits INDETERMINATE. Re-read the same accessible, never a
    # substitute found by name, before trusting either value of CHECKED.
    for row in rows:
        if row['native_role'] not in (*cv.CHECKBOXES, word.RADIO):
            continue
        try:
            import pyatspi as at
            node = row['id']
            node.clear_cache()
            require(node.get_process_id() == row['pid'] and node.getRoleName() == row['native_role']
                    and node.get_parent() == row['actual_parent'] == row['parent']
                    and node.name == row['name'])
            state = node.getState()
            require(not {'DEFUNCT', 'INDETERMINATE'} & row['states']
                    and state.contains(at.STATE_DEFUNCT) is False
                    and state.contains(at.STATE_INDETERMINATE) is False
                    and all(state.contains(getattr(at, 'STATE_' + flag)) is (flag in row['states'])
                            for flag in cv.AVAILABLE | {'FOCUSED', 'CHECKED'}))
        except WindowFailure:
            raise
        except Exception:
            raise WindowFailure(CONTROL) from None


def library(tree, files, selection):
    _, scope = word.section(tree, 'Saved documents', 'library-heading')
    require(not word.has(scope, word.LIBRARY_LOADING) and not cv.named_buttons(tree, 'Load more documents'))
    require(not word.has(tree, 'Review your packet', {'heading'}) and not word.has(tree, 'Saved packet', {'heading'}))
    _, history = word.section(tree, 'Saved reviews and packets', 'library-heading')
    require(not word.has(history, 'Saved reviews could not be loaded.')
            and not any(' · Packet version ' in text for row in history for text in cv.values(row)))
    boxes = [row for row in scope if row['native_role'] in cv.CHECKBOXES]
    radios = [row for row in scope if row['native_role'] == word.RADIO]
    require(len(boxes) == len(files) and not any(row['states'] & {'DEFUNCT', 'INDETERMINATE'} for row in boxes))
    confirm_choices(scope)
    if not files:
        require(not radios and not selection)
        word.leaf(tree, 'No saved PDF or Word documents were found.', 'library-file', scope)
        return (), ()
    require(files[0].filename == CV and len(files) <= 2)
    first, group = word.library_choice(tree, files[0])
    require(word.READY <= first['states'] and ('CHECKED' in first['states']) == bool(selection))
    if selection:
        require(group is not None)
        options, _ = word.role_radios(tree, group)
        require(radios == options and [row['name'] for row in radios if 'CHECKED' in row['states']]
                == (['CV'] if selection == 'cv' else []))
    else:
        require(group is None and not radios)
    if len(files) == 1:
        return (first,), radios
    require(files[1].filename == LETTER and files[0].version != files[1].version)
    return (first, letter_choice(tree, scope, files[1])), radios


def location(tree, files, selection):
    boxes, _ = library(tree, files, selection)
    index_in_packet = 1 if selection else 0
    box = boxes[index_in_packet]
    require(cv.focus_leaf(tree) == box and cv.AVAILABLE <= box['states'] and 'CHECKED' not in box['states'])
    _, scope = word.section(tree, 'Saved documents', 'library-heading')
    identity = word.leaf(tree, f'{files[index_in_packet].filename} · Version {files[index_in_packet].version}', 'library-file', scope)
    guidance = word.leaf(tree, GUIDANCE, 'library-file', scope)
    go = action(tree, scope, 'Go to this file')
    stop = action(tree, scope, 'Stop looking')
    index = cv.index_nodes(tree)
    target = cv.unique(box['description_ids'], CONTROL)
    require(target in go['description_ids'] and len(go['description_ids']) == 2)
    for key, leaf in ((target, guidance), (next(item for item in go['description_ids'] if item != target), identity)):
        owner = index.get(key)
        require(owner in scope and cv.visible_readonly(owner) and
                (owner == leaf or (leaf['parent'] == leaf['actual_parent'] == key and
                                   cv.values(owner) in (set(), {'\ufffc'}, cv.values(leaf)))))
    require(not any(other['description_ids'] for other in boxes if other != box))
    require(tree.index(identity) < tree.index(guidance) < tree.index(go) < tree.index(stop) < tree.index(box))
    return [[identity], [guidance], [box, index[box['label_ids'][0]]]]


def loaded(journey):
    def ready(tree):
        if not word.has(tree, 'Saved documents', {'heading'}):
            require(word.has(tree, 'Saved document', {'heading'}))
            return None
        if word.has(tree, word.LIBRARY_LOADING):
            _, rows = word.section(tree, 'Saved documents', 'library-heading')
            confirm_choices(rows)
            word.leaf(tree, word.LIBRARY_LOADING, 'library-file', rows)
            return None
        return True

    tree, view, _ = word.wait(journey, ready, 'library-file')
    return tree, view


def locate(journey, find, files, index, valid_until):
    activate(journey, FIND, find, valid_until)
    tree, view = loaded(journey)
    selection = 'cv' if index else None

    def groups(tree):
        return location(tree, files, selection)

    # Prove the app's reveal before any driver scroll or keyboard navigation.
    expected = groups(tree)[-1]
    require(all(in_view(node, view) for node in expected))
    journey.scan(groups, CONTROL, first=(tree, view), settle_last=True)
    return cv.control_binding(tree, expected[0])


def choose_cv(journey, files, binding, valid_until):
    tree, view = journey.snapshot()
    box, label = location(tree, files, None)[-1]
    require(cv.control_binding(tree, box) == binding and in_view(box, view) and in_view(label, view))
    current(valid_until)
    journey.key('space')
    def checked(tree):
        boxes = [row for row in tree if row['native_role'] in cv.CHECKBOXES and 'CHECKED' in row['states']]
        if not boxes:
            require(cv.control_binding(tree, location(tree, files, None)[-1][0]) == binding)
            return None
        choices, options = library(tree, files, 'choosing')
        require(cv.focus_leaf(tree) == choices[0])
        return options

    tree, _, radios = word.wait(journey, checked, 'library-selection')
    radio_binding = cv.control_binding(tree, radios[0])

    def target(tree):
        _, options = library(tree, files, 'choosing')
        require(cv.control_binding(tree, options[0]) == radio_binding)
        return [options[0]]

    word.focus_library(journey, target, 'library-role-focus')
    tree, view = journey.snapshot()
    radio = target(tree)[0]
    require(cv.focus_leaf(tree) == radio and cv.AVAILABLE <= radio['states'] and in_view(radio, view))
    current(valid_until)
    journey.key('space')

    def assigned(tree):
        if not any(row['native_role'] == word.RADIO and 'CHECKED' in row['states'] for row in tree):
            require(cv.focus_leaf(tree) == target(tree)[0])
            return None
        _, options = library(tree, files, 'cv')
        require(cv.focus_leaf(tree) == options[0])
        return options[0]

    _, view, selected = word.wait(journey, assigned, 'library-cv')
    require(cv.AVAILABLE <= selected['states'] and in_view(selected, view))


def visit(journey, scope, inputs, originals, valid_until):
    previous = journey.word_choice_inverse_labels
    try:
        return visit_originals(journey, scope, inputs, originals, valid_until)
    finally:
        journey.word_choice_inverse_labels = previous


def visit_originals(journey, scope, inputs, originals, valid_until):
    cold = originals is not None
    steps = iter(REOPEN_STEPS if cold else PREPARE_STEPS)
    files = tuple(originals) if cold else ()
    with stage(journey, next(steps), valid_until):
        packet(journey, scope)
        journey.word_choice_inverse_labels = True
        tree, _ = loaded(journey)
        require(len(files) == (2 if cold else 0))
        library(tree, files, None)
        require(not cv.named_buttons(tree, 'Stop looking'))

    results = []
    for index, filename in enumerate((CV, LETTER)):
        with stage(journey, next(steps), valid_until):
            def entry(tree):
                library(tree, files, 'cv' if index else None)
                return cv.ready_packet_entry(tree)[0]

            activate(journey, cv.PREPARE_MATERIAL, entry, valid_until, reverse=bool(index))
            journey.word_choice_inverse_labels = False
            first = journey.material_entry(inputs)
            journey.scan(lambda tree: cv.material_form(tree, inputs), CONTROL, first=first)
            if cold:
                open_original(journey, files[index], valid_until)
                result, find = read_review(journey, inputs, filename, files[index], saved=True)
            else:
                draft, save = create(journey, inputs, filename, valid_until)
        if not cold:
            with stage(journey, next(steps), valid_until):
                activate(journey, SAVE, save, valid_until)
                result, find = read_review(journey, inputs, filename, draft, saved=True)
                files += (result,)
        results.append(result)
        with stage(journey, next(steps), valid_until):
            if index:
                require(results[0].operation != result.operation and results[0].version != result.version
                        and results[0].digest == result.digest)
            journey.word_choice_inverse_labels = True
            binding = locate(journey, find, files, index, valid_until)
        if not index:
            with stage(journey, next(steps), valid_until):
                choose_cv(journey, files, binding, valid_until)
    return tuple(results)


def prepare(journey, scope, inputs, valid_until):
    return visit(journey, scope, inputs, None, valid_until)


def reopen(journey, scope, inputs, originals, valid_until):
    if originals is None:
        raise OriginalFailure(REOPEN_STEPS[0])
    return visit(journey, scope, inputs, originals, valid_until)
