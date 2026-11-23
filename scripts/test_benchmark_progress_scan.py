import unittest
from unittest.mock import patch

from benchmark_progress_scan import arm


class ProgressScanTests(unittest.TestCase):
    @patch('benchmark_progress_scan.time.sleep')
    @patch('benchmark_progress_scan.proc_usage', return_value={'rss_bytes': 10, 'cpu_seconds': 1})
    @patch('benchmark_progress_scan.request')
    def test_scan_boundary_and_rejected_writes_do_not_enter_latency_percentile(self, request, *_):
        def running(value):
            return 200, {'running': value}

        request.side_effect = [
            running(True), (200, {'applied': True}), running(True),
            running(True), (503, {}), running(True),
            running(True), (200, {'applied': True}), running(False),
            running(False),
        ]
        result, sequence = arm(1, 'fixture', 4, 10, True, 7, 1)
        self.assertEqual(sequence, 10)
        self.assertEqual(result['attempted'], 3)
        self.assertEqual(result['bracketed_successes'], 1)
        self.assertEqual(result['errors'], 1)
        self.assertEqual(result['p95_ms'], result['rows'][0]['ms'])
        self.assertFalse(result['rows'][2]['bracketed'])
        self.assertEqual(request.call_args_list[4].args[3]['Sequence'], 9)
