"""Start a repository-scoped DeepSeek session through the Claude Code CLI."""
import argparse
import getpass
import os
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
ENDPOINT = "https://api.deepseek.com/anthropic"
MODELS = {"deepseek-flash": "deepseek-flash[1m]", "deepseek-v4-pro": "deepseek-v4-pro"}


def client_env(key, model):
    # Isolate provider selection and authentication from existing Claude sessions.
    env = os.environ.copy()
    for name in list(env):
        if name.startswith(("ANTHROPIC_", "CLAUDE_CODE_USE_")) or name in {
            "DEEPSEEK_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN_FILE_DESCRIPTOR",
            "CLAUDE_CODE_API_KEY_FILE_DESCRIPTOR", "GH_TOKEN", "GITHUB_TOKEN", "OPENAI_API_KEY",
        }:
            del env[name]
    env.update(
        ANTHROPIC_BASE_URL=ENDPOINT,
        ANTHROPIC_AUTH_TOKEN=key,
        ANTHROPIC_MODEL=MODELS[model],
        ANTHROPIC_DEFAULT_OPUS_MODEL=MODELS[model],
        ANTHROPIC_DEFAULT_SONNET_MODEL=MODELS[model],
        ANTHROPIC_DEFAULT_HAIKU_MODEL="deepseek-flash",
        CLAUDE_CODE_SUBAGENT_MODEL="deepseek-flash",
    )
    return env


def main(args=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model", choices=MODELS, default="deepseek-flash")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="offline prerequisite check only")
    mode.add_argument("--ask-key", action="store_true", help="prompt privately for a session key")
    parser.add_argument("--print", action="store_true", help="send a single prompt and exit")
    parser.add_argument("prompt", nargs="?", help="optional initial message")
    opts = parser.parse_args(args)
    if opts.check and (opts.prompt or opts.print):
        parser.error("--check cannot send a prompt")
    if (opts.print and not opts.prompt) or (opts.prompt and opts.prompt.startswith("-")):
        parser.error("provide a prompt that does not start with a dash")

    client = shutil.which("claude")
    key = os.environ.get("DEEPSEEK_API_KEY", "").strip()
    if opts.check:
        print("Claude Code:", "installed" if client else "missing")
        print("DEEPSEEK_API_KEY:", "set" if key else "missing")
        print("Model:", MODELS[opts.model])
        return 0 if client and key else 1
    if not client:
        print("Install Claude Code and check PATH. See DEEPSEEK.md.", file=sys.stderr)
        return 1
    if opts.ask_key:
        if not sys.stdin.isatty():
            print("--ask-key requires an interactive terminal", file=sys.stderr)
            return 1
        key = getpass.getpass("DeepSeek API key: ").strip()
    if not key:
        print("Set DEEPSEEK_API_KEY or use --ask-key. See DEEPSEEK.md.", file=sys.stderr)
        return 1

    command = [client, "--append-system-prompt",
               "Follow AGENTS.md and WORKFLOW.md in this checkout. "
               "Before editing, verify the claimed issue, owner, branch and file scope. "
               "Do not push directly to main or disclose credentials."]
    if opts.print:
        command.append("--print")
    if opts.prompt:
        command.append(opts.prompt)
    try:
        return subprocess.run(command, cwd=ROOT, env=client_env(key, opts.model)).returncode
    except OSError as error:
        print(f"Unable to start Claude Code ({error.strerror}).", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
