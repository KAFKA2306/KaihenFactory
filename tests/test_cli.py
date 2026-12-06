import subprocess
import sys
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
CLI = ROOT / "src" / "kaihenfactory" / "kaihen.py"


class CliHelpTests(unittest.TestCase):
    def test_create_avatar_help_prints_usage_without_running_the_job(self):
        result = subprocess.run(
            [sys.executable, str(CLI), "create-avatar", "--help"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            timeout=20,
        )

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("create-avatar [--review]", result.stdout)
        self.assertNotIn("Unknown command", result.stderr)


if __name__ == "__main__":
    unittest.main()
