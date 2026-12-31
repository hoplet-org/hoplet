import unittest

from vps import allocator, summarize


class BenchmarkTests(unittest.TestCase):
    def test_allocator_detection(self):
        libc = "/usr/lib/libc.so.6"
        self.assertEqual(allocator(libc), "glibc")
        for name in ("jemalloc", "mimalloc"):
            self.assertEqual(allocator(libc + f"\n/usr/lib/lib{name}.so.2"), name)
        with self.assertRaises(ValueError):
            allocator(libc + "\n/libjemalloc.so\n/libmimalloc.so")

    def test_summary_excludes_deploy_spike_from_steady_rss(self):
        samples = [(0, 1, 900, "pid"), (60, 10, 100, "pid"), (120, 61, 200, "pid")]
        result = summarize(samples, list(range(100, 0, -1)), 60)
        self.assertEqual(result["latency_ms"], {"p50": 50, "p95": 95, "p99": 99})
        self.assertEqual(result["cpu_percent_one_core"], 50)
        self.assertEqual(result["rss_peak_sampled_kib"], 900)
        self.assertEqual(result["rss_final_minute_median_kib"], 150)
        with self.assertRaises(ValueError):
            summarize(samples, [1], 61)
        with self.assertRaises(ValueError):
            summarize([*samples, (121, 0, 0, "other")], [1], 60)
