"""Repository-wide workflow rules for the release path, and the control tests.

These checks read workflow text only. They do not run GitHub Actions or read
an environment, a secret or a cache. They hold three rules of the protected
release run (design W, sections 3, 4 and 8):

- at most two jobs, each named here, reference the ``release-signing``
  environment, and no job computes its environment from an expression;
- no job restores or saves through the GitHub Actions cache, because release
  builds are cold;
- ``release-control-tests.yml`` runs the unit suites with ``contents: read``
  and no secret, no environment and no cache.
"""

from pathlib import Path
import re
import unittest


GITHUB = Path(__file__).resolve().parents[1]
CONTROL = GITHUB / "workflows/release-control-tests.yml"
SIGNING = "release-signing"
# (workflow, job) pairs that may reference the release-signing environment.
SIGNING_JOBS = frozenset({
    ("workflows/verify-release-secrets.yml", "verify"),
    ("workflows/release-publish.yml", "publish"),
})
# (workflow, job) pairs that may use a GitHub Actions cache. None may: release
# runs restore no cache (design W, section 4), and no other workflow needs one.
CACHE_JOBS = frozenset()
CACHE_ACTION = re.compile(
    r"""^\s*(?:-\s+)?uses:\s*['"]?(?:actions/cache|swatinem/rust-cache)(?:[/@'"\s]|$)""",
    re.IGNORECASE)
PINNED = re.compile(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_./-]+@[0-9a-f]{40}")
SUITES = (".github/release-drafts", ".github/scripts")


def workflow_files():
    """Every workflow the repository registers, drafts, or composes."""
    files = [*GITHUB.glob("workflows/*.yml"), *GITHUB.glob("workflows/*.yaml"),
             *GITHUB.glob("release-drafts/*.yml"), *GITHUB.glob("release-drafts/*.yaml"),
             *GITHUB.glob("actions/**/action.yml"), *GITHUB.glob("actions/**/action.yaml")]
    return sorted(files)


def code(lines):
    """Drop whole-line comments; the rules apply to what YAML reads."""
    return [line for line in lines if line.strip() and not line.lstrip().startswith("#")]


def split_jobs(text, name):
    """Return the lines outside ``jobs`` and each job's lines, failing closed."""
    lines = text.splitlines()
    starts = [index for index, line in enumerate(lines) if re.fullmatch(r"jobs:\s*(#.*)?", line)]
    if not starts:
        return lines, {}
    if len(starts) != 1:
        raise AssertionError(f"{name}: more than one jobs mapping")
    top, jobs, current = lines[:starts[0]], {}, None
    for line in lines[starts[0] + 1:]:
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        indent = len(line) - len(line.lstrip(" "))
        if indent == 0:
            top.append(line)
            current = None
            continue
        if indent == 2:
            match = re.fullmatch(r"  ([A-Za-z_][A-Za-z0-9_-]*):\s*(#.*)?", line)
            if match is None:
                raise AssertionError(f"{name}: unreadable job line {line!r}")
            current = match.group(1)
            if current in jobs:
                raise AssertionError(f"{name}: job {current} appears twice")
            jobs[current] = []
            continue
        if current is None or indent < 4:
            raise AssertionError(f"{name}: unreadable line under jobs {line!r}")
        jobs[current].append(line)
    if not jobs:
        raise AssertionError(f"{name}: no jobs parsed")
    return top, jobs


def environment(lines):
    """Return a job's literal environment name, or None; refuse expressions."""
    for index, line in enumerate(lines):
        match = re.fullmatch(r"    environment:\s*(.*?)\s*", line)
        if match is None:
            continue
        value = match.group(1)
        if not value or value.startswith("{"):
            # A mapping, inline or on the more indented lines that follow.
            body = value
            for follow in lines[index + 1:] if not value else ():
                if len(follow) - len(follow.lstrip(" ")) <= 4:
                    break
                body += "\n" + follow
            named = re.search(r"\bname:\s*([^,}\n]+)", body)
            value = named.group(1).strip() if named else ""
        if "${{" in value or not value:
            raise AssertionError(f"environment is not a literal name: {line.strip()!r}")
        return value.strip("'\"")
    return None


def scan(files=None):
    """Return {(workflow, job): lines} and {workflow: top lines} for ``files``."""
    jobs, tops = {}, {}
    for path in workflow_files() if files is None else files:
        name = path.relative_to(GITHUB).as_posix() if path.is_relative_to(GITHUB) else path.name
        top, blocks = split_jobs(path.read_text(encoding="utf-8"), name)
        tops[name] = code(top)
        for job, lines in blocks.items():
            jobs[(name, job)] = code(lines)
    return jobs, tops


def signing_jobs(jobs, tops):
    """Return the jobs that reference release-signing, refusing hidden routes."""
    found = set()
    for key, lines in jobs.items():
        named = environment(lines)
        if named == SIGNING or any(SIGNING in line for line in lines):
            found.add(key)
    for name, lines in tops.items():
        if any(SIGNING in line for line in lines):
            raise AssertionError(f"{name}: names {SIGNING} outside a job")
    return found


def cache_jobs(jobs, tops):
    found = {key for key, lines in jobs.items() if any(CACHE_ACTION.match(line) for line in lines)}
    found |= {(name, None) for name, lines in tops.items()
              if any(CACHE_ACTION.match(line) for line in lines)}
    return found


class SigningEnvironmentTests(unittest.TestCase):
    def test_at_most_two_named_jobs_reference_release_signing(self):
        found = signing_jobs(*scan())
        self.assertLessEqual(found, SIGNING_JOBS, "unlisted job references release-signing")
        self.assertLessEqual(len(found), 2)
        self.assertIn(("workflows/verify-release-secrets.yml", "verify"), found,
                      "the detector no longer sees the known reference")

    def test_no_job_computes_its_environment(self):
        jobs, _ = scan()
        for key, lines in jobs.items():
            with self.subTest(job=key):
                environment(lines)

    def test_detector_sees_every_way_to_name_the_environment(self):
        cases = {
            "inline": "    environment: release-signing\n",
            "quoted": "    environment: 'release-signing'\n",
            "mapping": "    environment:\n      name: release-signing\n      url: https://x\n",
            "flow": "    environment: { name: release-signing }\n",
            "input": "    uses: ./.github/workflows/x.yml\n    with:\n      target: release-signing\n",
        }
        for label, body in cases.items():
            with self.subTest(form=label):
                jobs, tops = self.parse(f"on: push\njobs:\n  other:\n{body}    runs-on: x\n")
                self.assertEqual(signing_jobs(jobs, tops), {("x.yml", "other")})
        for label, body in {
            "expression": "    environment: ${{ inputs.target }}\n",
            "mapped expression": "    environment:\n      name: ${{ inputs.target }}\n",
        }.items():
            with self.subTest(form=label), self.assertRaisesRegex(AssertionError, "not a literal"):
                signing_jobs(*self.parse(f"on: push\njobs:\n  other:\n{body}    runs-on: x\n"))
        with self.assertRaisesRegex(AssertionError, "outside a job"):
            signing_jobs(*self.parse("on: push\nenv:\n  TARGET: release-signing\njobs:\n  a:\n    runs-on: x\n"))
        jobs, tops = self.parse("# release-signing in a comment\non: push\njobs:\n"
                                "  a:\n    environment: other\n    runs-on: x\n")
        self.assertEqual(signing_jobs(jobs, tops), set())

    def parse(self, text):
        top, blocks = split_jobs(text, "x.yml")
        return {("x.yml", job): code(lines) for job, lines in blocks.items()}, {"x.yml": code(top)}


class CacheTests(unittest.TestCase):
    def test_no_job_uses_the_actions_cache(self):
        self.assertEqual(cache_jobs(*scan()) - CACHE_JOBS, set(),
                         "release runs build cold; list a non-release exception in CACHE_JOBS")
        self.assertEqual(CACHE_JOBS, frozenset(), "an exception must not name a release job")

    def test_detector_sees_cache_actions(self):
        for line in ("      - uses: actions/cache@" + "a" * 40,
                     "      - uses: actions/cache/restore@v4",
                     "        uses: 'actions/cache/save@v4'",
                     "      - uses: Swatinem/rust-cache@v2"):
            with self.subTest(line=line):
                self.assertTrue(CACHE_ACTION.match(line))
        for line in ("      - uses: actions/cache-like@v1", "      - run: echo actions/cache@v4",
                     "      - uses: actions/checkout@v4"):
            with self.subTest(line=line):
                self.assertFalse(CACHE_ACTION.match(line))


class ControlTestsWorkflowTests(unittest.TestCase):
    def setUp(self):
        self.text = CONTROL.read_text(encoding="utf-8")
        top, jobs = split_jobs(self.text, CONTROL.name)
        self.top = "\n".join(top) + "\n"
        self.assertEqual(list(jobs), ["control_tests"], "one short job only")
        self.job = "\n".join(jobs["control_tests"]) + "\n"

    def test_runs_on_pull_requests_and_pushes_to_main(self):
        self.assertIn(
            "on:\n"
            "  pull_request:\n    branches: [main]\n"
            "  push:\n    branches: [main]\n"
            "  workflow_dispatch:\n", self.top)
        self.assertNotIn("pull_request_target", self.text)
        self.assertNotIn("paths", self.top, "a path filter would leave a required check pending")

    def test_reads_contents_only_with_no_secret_environment_or_token(self):
        self.assertIn("\npermissions:\n  contents: read\n", self.top)
        self.assertEqual(self.text.count("permissions:"), 1, "no job widens permissions")
        for forbidden in ("secrets", "environment:", "id-token", "github.token", "GITHUB_TOKEN",
                          "vars.", "write"):
            self.assertNotIn(forbidden, self.text)

    def test_one_short_job_on_jammy_system_python(self):
        self.assertIn("    runs-on: ubuntu-22.04\n", self.job)
        minutes = re.search(r"\n    timeout-minutes: (\d+)\n", self.job)
        self.assertIsNotNone(minutes)
        self.assertLessEqual(int(minutes.group(1)), 10)
        self.assertNotIn("setup-python", self.text)
        self.assertIn("sys.version_info[:2] == (3, 10)", self.job)
        for suite in SUITES:
            self.assertIn(f"python3 -B -m unittest discover -s {suite} -p 'test_*.py'\n", self.job)

    def test_cancels_superseded_pull_request_runs_only(self):
        self.assertIn("\nconcurrency:\n", self.top)
        self.assertIn("  cancel-in-progress: ${{ github.event_name == 'pull_request' }}\n", self.top)
        group = re.search(r"\n  group: (.+)\n", self.top).group(1)
        self.assertIn("github.workflow", group)
        self.assertIn("github.event.pull_request.number || github.ref", group)

    def test_actions_are_pinned_and_checkout_keeps_no_credentials(self):
        uses = re.findall(r"uses:\s*(\S+)", self.text)
        self.assertEqual(uses, ["actions/checkout@11d5960a326750d5838078e36cf38b85af677262"])
        for action in uses:
            self.assertRegex(action, PINNED)
        self.assertIn("          persist-credentials: false\n", self.job)

    def test_does_not_require_real_tools_yet(self):
        self.assertNotIn("INTCAD_REQUIRE_REAL_TOOLS", self.text)


if __name__ == "__main__":
    unittest.main()
