import datetime as dt
import unittest


class DiagnosticRunnerRouteTests(unittest.TestCase):
    def test_only_reserved_monotonic_numbers_select_blacksmith(self):
        import diagnostic_runner_route

        self.assertTrue(hasattr(diagnostic_runner_route, "select_backend"), "monotonic selector is missing")
        select = diagnostic_runner_route.select_backend
        today = dt.date(2026, 12, 5)
        for number in ("9", "12", "16"):
            with self.subTest(number=number):
                self.assertEqual(select("2026-12:9:16", number, today), "blacksmith")
        for number in ("", "0", "8", "17", "09", "12\n", "x"):
            with self.subTest(number=number):
                self.assertEqual(select("2026-12:9:16", number, today), "github")

    def test_invalid_or_expired_reservations_keep_the_github_route(self):
        import diagnostic_runner_route

        self.assertTrue(hasattr(diagnostic_runner_route, "select_backend"), "monotonic selector is missing")
        select = diagnostic_runner_route.select_backend
        today = dt.date(2026, 12, 5)
        for invalid in ("", "disabled", "2026-11:9:16", "2027-01:9:16", "2026-12:9:17", "2026-12:12:9",
                        "2026-12:0:8", "2026-12:09:16", "2026-12:9:16\n", "2026-12:9"):
            with self.subTest(invalid=invalid):
                self.assertEqual(select(invalid, "10", today), "github")
        self.assertEqual(select("2026-12:9:16", "10", dt.date(2027, 1, 1)), "github")


if __name__ == "__main__":
    unittest.main()
