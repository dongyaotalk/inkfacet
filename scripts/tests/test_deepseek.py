"""Exercise the optional launcher offline, without Claude Code or a real API key."""
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from unittest import TestCase, skipIf
from unittest.mock import patch

from scripts import deepseek


class DeepSeekTests(TestCase):
    def run_launcher(self, args, env, client="/fake/claude"):
        output = StringIO()
        with (patch.dict(os.environ, env, clear=True),
              patch("scripts.deepseek.shutil.which", return_value=client),
              patch("scripts.deepseek.subprocess.run") as run,
              redirect_stdout(output), redirect_stderr(output)):
            run.return_value.returncode = 17
            original = os.environ.copy()
            status = deepseek.main(args)
            self.assertEqual(os.environ.copy(), original)
            self.assertNotIn("dummy-secret", output.getvalue())
            return status, run, output.getvalue()

    def test_offline_check_never_starts_the_client(self):
        for env, client, expected in [
            ({}, None, 1), ({}, "claude", 1),
            ({"DEEPSEEK_API_KEY": "dummy-secret"}, "claude", 0),
        ]:
            status, run, message = self.run_launcher(["--check"], env, client)
            self.assertEqual(status, expected)
            self.assertIn("DEEPSEEK_API_KEY", message)
            run.assert_not_called()

    def test_missing_key_or_client_fails_closed(self):
        for env, client in [({"ANTHROPIC_API_KEY": "other"}, "claude"),
                            ({"DEEPSEEK_API_KEY": "  "}, "claude"),
                            ({"DEEPSEEK_API_KEY": "dummy-secret"}, None)]:
            status, run, _ = self.run_launcher([], env, client)
            self.assertNotEqual(status, 0)
            run.assert_not_called()

    def test_process_only_credentials_and_explicit_model(self):
        env = {"DEEPSEEK_API_KEY": "dummy-secret", "ANTHROPIC_API_KEY": "other",
               "ANTHROPIC_BASE_URL": "https://example.invalid",
               "CLAUDE_CODE_OAUTH_TOKEN": "other", "CLAUDE_CODE_USE_BEDROCK": "1"}
        prompt = "核对任务 #3 和两个文件"
        status, run, _ = self.run_launcher(["--model", "deepseek-v4-pro", "--print", prompt], env)
        self.assertEqual(status, 17)
        argv = run.call_args.args[0]
        options = run.call_args.kwargs
        self.assertEqual(options["cwd"], Path(__file__).resolve().parents[2])
        self.assertEqual(argv[-2:], ["--print", prompt])
        self.assertNotIn("dummy-secret", str(argv))
        self.assertNotIn("shell", options)
        child = options["env"]
        self.assertEqual(child["ANTHROPIC_BASE_URL"], "https://api.deepseek.com/anthropic")
        self.assertEqual(child["ANTHROPIC_AUTH_TOKEN"], "dummy-secret")
        self.assertEqual(child["ANTHROPIC_MODEL"], "deepseek-v4-pro")
        self.assertEqual(child["ANTHROPIC_DEFAULT_SONNET_MODEL"], "deepseek-v4-pro")
        self.assertFalse(set(env).difference({"ANTHROPIC_BASE_URL"}).intersection(child))

    @skipIf(os.name == "nt", "the fake executable uses a POSIX shebang")
    def test_fake_client_from_another_directory(self):
        with tempfile.TemporaryDirectory() as temp:
            client = Path(temp, "claude")
            client.write_text(
                "#!/usr/bin/env python3\n"
                "import os, sys\n"
                "from pathlib import Path\n"
                "assert Path('AGENTS.md').is_file() and Path('WORKFLOW.md').is_file()\n"
                "assert os.environ['ANTHROPIC_AUTH_TOKEN'] == 'dummy-secret'\n"
                "assert os.environ['ANTHROPIC_MODEL'] == 'deepseek-flash[1m]'\n"
                "assert sys.argv[-1] == 'inspect the page'\n"
                "print('fake client ran')\n", encoding="utf-8")
            client.chmod(0o700)
            env = {"PATH": temp + os.pathsep + os.environ["PATH"], "DEEPSEEK_API_KEY": "dummy-secret"}
            result = subprocess.run([sys.executable, deepseek.__file__, "inspect the page"],
                                    cwd=temp, env=env, capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout.strip(), "fake client ran")
            self.assertNotIn("dummy-secret", result.stderr)

    def test_private_prompt_is_scoped_to_client(self):
        with (patch("scripts.deepseek.sys.stdin.isatty", return_value=True),
              patch("scripts.deepseek.getpass.getpass", return_value="dummy-secret") as ask):
            status, run, _ = self.run_launcher(["--ask-key"], {})
        self.assertEqual(status, 17)
        ask.assert_called_once()
        self.assertEqual(run.call_args.kwargs["env"]["ANTHROPIC_AUTH_TOKEN"], "dummy-secret")
        self.assertNotIn("dummy-secret", str(run.call_args.args))

    def test_private_prompt_does_not_read_from_pipe(self):
        with (patch("scripts.deepseek.sys.stdin.isatty", return_value=False),
              patch("scripts.deepseek.getpass.getpass") as ask):
            status, run, _ = self.run_launcher(["--ask-key"], {})
        self.assertEqual(status, 1)
        ask.assert_not_called()
        run.assert_not_called()
