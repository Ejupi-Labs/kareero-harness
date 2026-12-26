"""Run the distinct retained Panta seed through the common guarded native libtest."""

from pathlib import Path

import installed_sourced_cv_producer as shared
from installed_sourced_cv_producer import PRODUCER_FAILURES, ProducerFailure
from installed_panta_cv_records import checked_seed_receipt


ACTION = 'seed-disposable-panta-sourced-cv'
SCHEMA = 'installed-panta-sourced-cv-seed-v1'


def private_environment(root):
    environment = shared.private_environment(root)
    environment['KAREERO_CAMPAIGN_ORDER_TEST_ACTION'] = ACTION
    return environment


def parse_output(raw):
    return shared._parse_output(raw, SCHEMA, checked_seed_receipt)


def produce(executable: Path, expected_digest: str, root: Path) -> dict:
    return shared._produce(executable, expected_digest, root, private_environment, parse_output)
