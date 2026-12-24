"""Independent Materials readback for one staged and committed native reorder."""

from datetime import datetime
import re

import later_word_save as later
import observe
import ordinary_publication_records as records


def require(condition):
    observe.require(condition, 'RESERVATION_RECORDS')


def draft_parent(rows, draft, route):
    require(route in ('campaign', 'panta') and observe.canonical_uuid(draft))
    require(len(rows['cv_drafts']) == 1 and len(rows['cv_drafts'][0]) == 6)
    owner, _, _, scope_raw, root, head = rows['cv_drafts'][0]
    require(owner == draft and observe.canonical_uuid(head) and observe.canonical_uuid(root))
    scope = observe.closed_json(scope_raw)
    require(type(scope) is dict and set(scope) == {'context', 'publication'})
    context = scope['context']
    route_key = 'campaignId' if route == 'campaign' else 'pantaContextId'
    require(type(context) is dict and set(context) == {route_key, 'assessmentId', 'selection'}
            and all(observe.canonical_uuid(context[key]) for key in (route_key, 'assessmentId')))
    selection = context['selection']
    require(type(selection) is dict and set(selection) == {'goalId', 'vacancyId', 'postingIndex', 'revision'}
            and observe.canonical_uuid(selection['goalId']) and (selection['postingIndex'] is None
                or type(selection['postingIndex']) is int and selection['postingIndex'] >= 0)
            and all(type(selection[key]) is str and observe.DIGEST.fullmatch(selection[key])
                    for key in ('vacancyId', 'revision')))
    revision = later.by_key(rows['cv_draft_revisions']).get(head)
    require(revision is not None and revision[1] == draft and type(revision[2]) is int and revision[2] > 0)
    prior = observe.closed_json(revision[3])
    require(type(prior) is dict and set(prior) == {'operation', 'parent', 'ordinal', 'author', 'savedAt', 'order'}
            and prior['ordinal'] == revision[2] and prior['author'] == 'Local editor')
    operation = prior['operation']
    require(type(operation) is dict and set(operation) == {'operationId', 'reviewDigest'}
            and operation['operationId'] == head and type(operation['reviewDigest']) is str
            and observe.DIGEST.fullmatch(operation['reviewDigest']))
    order = prior['order']
    require(type(order) is list and 2 <= len(order) <= 16
            and all(type(fact) is dict and set(fact) == {'id', 'revision'}
                    and all(observe.canonical_uuid(fact[key]) for key in ('id', 'revision')) for fact in order)
            and len({fact['id'] for fact in order}) == len(order))
    return scope, prior


def verify_stage(before, staged, draft, route):
    scope, prior = draft_parent(before, draft, route)
    require(set(before) == set(staged)
            and all(staged[name] == rows for name, rows in before.items() if name != 'cv_order_saves'))
    known = before['cv_order_saves']
    new = later.append_only(known, staged['cv_order_saves'])
    require(len(new) == 6)
    admission, request, owner, digest, raw, outcome = new
    require(type(admission) is int and admission == prior['ordinal'] == max((row[0] for row in known), default=0) + 1
            and observe.canonical_uuid(request) and not any(row[1] == request for row in known) and owner == draft
            and type(raw) is str and observe.digest(raw.encode()) == digest
            and type(outcome) is str and observe.closed_json(outcome) == {'state': 'pending'})
    require(observe.closed_json(raw) == {'binding': {'scope': scope, 'draftId': draft}, 'requestId': request,
            'parent': prior['operation'], 'order': prior['order'][::-1], 'intent': {'kind': 'reorder'}})
    return new


def verify_commit(before, after, stage, draft, route):
    scope, _ = draft_parent(before, draft, route)
    require(set(before) == set(after))
    committed = later.append_only(before['cv_order_saves'], after['cv_order_saves'])
    require(len(committed) == 6 and committed[:-1] == stage[:-1])
    outcome = observe.closed_json(committed[-1])
    require(type(outcome) is dict and set(outcome) == {'state', 'revision'} and outcome['state'] == 'committed')
    revision = outcome['revision']
    require(type(revision) is dict and set(revision) == {'operation', 'parent', 'ordinal', 'author', 'savedAt', 'order'})
    operation = revision['operation']
    require(type(operation) is dict and set(operation) == {'operationId', 'reviewDigest'}
            and observe.canonical_uuid(operation['operationId']) and operation['operationId'] != stage[1])
    timestamp = revision['savedAt']
    require(type(timestamp) is str and re.fullmatch(r'\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,9})?Z', timestamp))
    try:
        datetime.fromisoformat(timestamp.removesuffix('Z') + '+00:00')
    except ValueError:
        require(False)
    binding_digest = observe.digest(records.canonical({'scope': scope, 'draftId': draft, 'revision': operation}))
    # The existing reorder row checks prove the new review, bytes, section
    # provenance, previous rows, exact ancestry and the absence of a file claim.
    # Here the matched pending row, rather than an actor digest, binds the edit.
    require(later.verify_preparation(before, after, operation['operationId'], binding_digest, route) == draft)
    revision_row = later.by_key(after['cv_draft_revisions'])[operation['operationId']]
    require(observe.closed_json(revision_row[3]) == revision)
    return revision
