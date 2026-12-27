"""Exact fresh qualification schema inventory from the reviewed native stores."""

GOALS = (
    ('index', 'sqlite_autoindex_goals_1', 'goals',
     None),
    ('table', 'goals', 'goals',
     'CREATE TABLE goals (id TEXT PRIMARY KEY NOT NULL, title TEXT NOT NULL, aim TEXT, created_at TEXT NOT NULL)'),
)

VACANCIES = (
    ('index', 'goal_vacancies_by_check', 'vacancies',
     'CREATE INDEX goal_vacancies_by_check ON vacancies(goal_id, checked_ns DESC, vacancy_id)'),
    ('index', 'sqlite_autoindex_vacancies_1', 'vacancies',
     None),
    ('index', 'sqlite_autoindex_vacancies_2', 'vacancies',
     None),
    ('table', 'vacancies', 'vacancies',
     'CREATE TABLE vacancies(\n'
     '    goal_id TEXT NOT NULL,\n'
     '    provider TEXT NOT NULL,\n'
     '    listing_id TEXT NOT NULL,\n'
     '    vacancy_id TEXT NOT NULL UNIQUE,\n'
     '    checked_ns INTEGER NOT NULL,\n'
     '    record TEXT NOT NULL,\n'
     '    PRIMARY KEY(goal_id,provider,listing_id)\n'
     ') STRICT'),
)

SOURCES = (
    ('index', 'sqlite_autoindex_pending_sources_1', 'pending_sources',
     None),
    ('index', 'sqlite_autoindex_pending_sources_2', 'pending_sources',
     None),
    ('table', 'pending_sources', 'pending_sources',
     'CREATE TABLE pending_sources(id TEXT PRIMARY KEY NOT NULL, goal_id TEXT NOT NULL, operation_id TEXT UNIQUE NOT NULL, tuple_hash TEXT NOT NULL, state INTEGER NOT NULL CHECK(state IN (0,1,2)), record TEXT, digest TEXT, CHECK((state=0 AND record IS NOT NULL AND digest IS NOT NULL) OR (state IN (1,2) AND record IS NULL AND digest IS NULL))) STRICT'),
)

PROVIDER = (
    ('index', 'active_collections_by_goal', 'retained_collections',
     'CREATE INDEX active_collections_by_goal ON retained_collections(goal,created,collection) WHERE removed=0'),
    ('index', 'brief_operations', 'attempts',
     'CREATE INDEX brief_operations ON attempts(brief,operation)'),
    ('index', 'collections_by_goal', 'retained_collections',
     'CREATE INDEX collections_by_goal ON retained_collections(goal,created,collection)'),
    ('index', 'one_in_flight', 'attempts',
     "CREATE UNIQUE INDEX one_in_flight ON attempts(state) WHERE state='in_flight'"),
    ('index', 'recent_attempts', 'attempts',
     'CREATE INDEX recent_attempts ON attempts(started)'),
    ('index', 'sqlite_autoindex_attempts_1', 'attempts',
     None),
    ('index', 'sqlite_autoindex_collection_attempts_1', 'collection_attempts',
     None),
    ('index', 'sqlite_autoindex_collection_attempts_2', 'collection_attempts',
     None),
    ('index', 'sqlite_autoindex_retained_collections_1', 'retained_collections',
     None),
    ('index', 'sqlite_autoindex_retained_collections_2', 'retained_collections',
     None),
    ('index', 'sqlite_autoindex_retained_outcomes_1', 'retained_outcomes',
     None),
    ('table', 'attempts', 'attempts',
     'CREATE TABLE attempts (\n'
     '        consent TEXT PRIMARY KEY NOT NULL CHECK(length(consent)=36),\n'
     '        brief TEXT NOT NULL CHECK(length(brief)=36),\n'
     '        operation BLOB NOT NULL CHECK(length(operation)=32),\n'
     '        started INTEGER NOT NULL CHECK(started>=0),\n'
     "        state TEXT NOT NULL CHECK(state IN ('in_flight','finished','retryable')),\n"
     "        retry_at INTEGER NOT NULL CHECK(retry_at>=0 AND (state='retryable' OR retry_at=0)),\n"
     '        admission_version INTEGER NOT NULL CHECK(admission_version=3)\n'
     '    ) STRICT'),
    ('table', 'collection_attempts', 'collection_attempts',
     'CREATE TABLE collection_attempts (\n'
     '        collection TEXT NOT NULL REFERENCES retained_collections(collection),\n'
     '        consent TEXT PRIMARY KEY NOT NULL REFERENCES attempts(consent),\n'
     '        ordinal INTEGER NOT NULL CHECK(ordinal BETWEEN 1 AND 4),\n'
     '        origin BLOB NOT NULL CHECK(length(origin)=32),\n'
     '        UNIQUE(collection,ordinal)\n'
     '    ) STRICT'),
    ('table', 'provider', 'provider',
     'CREATE TABLE provider (\n'
     '        singleton INTEGER PRIMARY KEY CHECK(singleton=1),\n'
     '        hold_until INTEGER NOT NULL CHECK(hold_until>=0),\n'
     '        last_clock INTEGER NOT NULL CHECK(last_clock>=0)\n'
     '    ) STRICT'),
    ('table', 'retained_collections', 'retained_collections',
     'CREATE TABLE retained_collections (\n'
     '        collection TEXT PRIMARY KEY NOT NULL CHECK(length(collection)=36),\n'
     '        goal TEXT NOT NULL CHECK(length(goal)=36),\n'
     '        brief TEXT NOT NULL UNIQUE CHECK(length(brief)=36),\n'
     "        provider TEXT NOT NULL CHECK(provider='Panta'),\n"
     '        header BLOB NOT NULL CHECK(length(header) BETWEEN 1 AND 4096),\n'
     '        created INTEGER NOT NULL CHECK(created>=0),\n'
     '        removed INTEGER NOT NULL DEFAULT 0 CHECK(removed IN (0,1)),\n'
     "        CHECK((removed=0 AND substr(header,1,1)<>X'00') OR\n"
     "            (removed=1 AND length(header)=53 AND substr(header,1,5)=X'004b524601'\n"
     "             AND substr(header,6,16)<>X'00000000000000000000000000000000'))\n"
     '    ) STRICT'),
    ('table', 'retained_outcomes', 'retained_outcomes',
     'CREATE TABLE retained_outcomes (\n'
     '        consent TEXT PRIMARY KEY NOT NULL REFERENCES collection_attempts(consent),\n'
     '        format INTEGER NOT NULL CHECK(format=1),\n'
     '        observed INTEGER NOT NULL CHECK(observed>=0),\n'
     '        outcome BLOB NOT NULL CHECK(length(outcome) BETWEEN 1 AND 65536),\n'
     '        digest BLOB NOT NULL CHECK(length(digest)=32)\n'
     '    ) STRICT'),
    ('table', 'retention_store', 'retention_store',
     'CREATE TABLE retention_store (\n'
     '        singleton INTEGER PRIMARY KEY CHECK(singleton=1),\n'
     '        binding BLOB NOT NULL CHECK(length(binding)=32),\n'
     '        first_consent TEXT NOT NULL REFERENCES attempts(consent) DEFERRABLE INITIALLY DEFERRED\n'
     '    ) STRICT'),
)
