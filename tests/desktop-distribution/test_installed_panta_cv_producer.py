"""The retained Panta seed must use its own exact guarded libtest action."""

import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import installed_panta_cv_producer as panta
import installed_panta_cv_records as records
import installed_sourced_cv_producer as campaign
from test_installed_panta_cv_records import NOW, seed


class PantaProducerControls(unittest.TestCase):
    def failure(self):
        return self.assertRaises(campaign.ProducerFailure)

    def test_panta_producer_has_private_environment_and_a_distinct_fixed_action(self):
        with tempfile.TemporaryDirectory() as name:
            home = Path(name).resolve()
            paths = {key: home / leaf for key, leaf in {'XDG_DATA_HOME': 'data', 'XDG_CONFIG_HOME': 'config',
                     'XDG_CACHE_HOME': 'cache', 'XDG_STATE_HOME': 'state', 'XDG_RUNTIME_DIR': 'runtime'}.items()}
            for path in paths.values():
                path.mkdir(mode=0o700)
            root = paths['XDG_DATA_HOME'] / campaign.APPLICATION
            root.mkdir(mode=0o700)
            env = {'HOME': str(home), **{key: str(value) for key, value in paths.items()},
                   'GITHUB_TOKEN': 'synthetic secret', 'DISPLAY': ':99', 'KAREERO_CAMPAIGN_ORDER_TEST_ACTION': 'foreign'}
            with patch.dict(campaign.os.environ, env, clear=True):
                original = campaign.private_environment(root)
                actual = panta.private_environment(root)
                self.assertEqual(original['KAREERO_CAMPAIGN_ORDER_TEST_ACTION'], 'seed-disposable-sourced-cv')
                self.assertEqual(actual, original | {'KAREERO_CAMPAIGN_ORDER_TEST_ACTION': 'seed-disposable-panta-sourced-cv'})
                self.assertEqual(campaign.os.environ['KAREERO_CAMPAIGN_ORDER_TEST_ACTION'], 'foreign')
                (root / 'existing').touch()
                with self.failure():
                    panta.private_environment(root)
            with patch.dict(campaign.os.environ, env | {'XDG_RUNTIME_DIR': '/outside'}, clear=True), self.failure():
                panta.private_environment(root)

    def test_only_one_completed_panta_seed_with_the_exact_retained_identities_is_accepted(self):
        value = seed()
        receipt = json.dumps(value, separators=(',', ':'))
        line = 'test ' + campaign.TEST_NAME + ' ...'
        summary = 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 42 filtered out; finished in 0.10s'
        def output(*parts):
            return ('running 1 test\n' + '\n'.join(parts) + '\n').encode()
        with patch.object(records.time, 'time', return_value=NOW):
            self.assertEqual(panta.parse_output(output(line, receipt, 'ok', summary)), value)
            self.assertEqual(panta.parse_output(output(receipt, line + ' ok', summary)), value)
            for altered in (value | {'schema': campaign.SCHEMA}, value | {'chosen': value['namesake']},
                            value | {'validUntil': NOW - 1}, value | {'unbounded': 'extra'}):
                with self.failure():
                    panta.parse_output(output(json.dumps(altered, separators=(',', ':')), line + ' ok', summary))
            for parts in ((receipt, line, summary), (line + ' ok', summary), (receipt, receipt, line + ' ok', summary),
                          (receipt, 'test foreign ... ok', summary), (receipt, line + ' ok', summary, 'extra text'),
                          (receipt, line + ' ok', summary.replace('1 passed', '2 passed'))):
                with self.failure():
                    panta.parse_output(output(*parts))
        with self.failure():
            campaign.parse_output(output(receipt, line + ' ok', summary))

    def test_panta_launch_uses_the_same_closed_process_witness_and_fixed_parser(self):
        with patch.object(campaign, '_produce', return_value={'private': True}) as process:
            self.assertEqual(panta.produce(Path('/producer'), 'a' * 64, Path('/profile')), {'private': True})
            process.assert_called_once_with(Path('/producer'), 'a' * 64, Path('/profile'),
                                            panta.private_environment, panta.parse_output)


if __name__ == '__main__':
    unittest.main()
