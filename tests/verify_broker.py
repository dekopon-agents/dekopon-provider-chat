#!/usr/bin/env python3
"""Offline startup witnesses using brokerd 0.133.0 and a synthetic bearer token."""
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
FIXTURE = ROOT / "tests" / "fixtures"
BROKER = os.environ.get("DEKOPON_BROKERD", "dekopon-brokerd")
COMPONENT = pathlib.Path(os.environ.get("DEKOPON_PROVIDER_COMPONENT", ROOT / "chat-provider.wasm"))
SECRET_NAMES = (
    "slack-history", "slack-history-agent", "slack-threads", "slack-threads-agent", "slack-roster", "slack-roster-agent",
    "discord-history", "discord-history-agent",
    "slack-canvas-locate", "slack-canvas-read",
)


def command(*argv):
    return subprocess.run([BROKER, *map(str, argv)], capture_output=True, text=True, timeout=25)


def boot(config, ready=False):
    proc = subprocess.Popen([BROKER, "--config", str(config)], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    try:
        if ready:
            deadline = time.monotonic() + 20
            while time.monotonic() < deadline and proc.poll() is None and not (config.parent / "broker.sock").exists():
                time.sleep(0.1)
            if not (config.parent / "broker.sock").exists():
                raise AssertionError(proc.communicate(timeout=5))
            proc.terminate()
        stdout, stderr = proc.communicate(timeout=25)
        return proc.returncode, stdout + stderr
    except (subprocess.TimeoutExpired, AssertionError):
        proc.kill()
        proc.communicate(timeout=5)
        raise


def fixture():
    temporary = tempfile.TemporaryDirectory(prefix="chat-broker-", dir="/tmp")
    path = pathlib.Path(temporary.name)
    os.chmod(path, 0o700)
    for name in ("broker.yaml", "secret-map.yaml", "policies.cedar"):
        shutil.copyfile(FIXTURE / name, path / name)
        os.chmod(path / name, 0o600)
    shutil.copyfile(COMPONENT, path / "chat-provider.wasm")
    os.chmod(path / "chat-provider.wasm", 0o600)
    secret_map = path / "secret-map.yaml"
    secret_map.write_text(secret_map.read_text().replace("FIXTURE_DIR", str(path)))
    for name in SECRET_NAMES:
        token = path / f"{name}.token"
        descriptor = os.open(token, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
        with os.fdopen(descriptor, "w") as handle:
            handle.write(f"synthetic-not-a-real-token-{name}")
    config = path / "broker.yaml"
    config.write_text(config.read_text().replace("TEST_UID", str(os.getuid())).replace("SOCKET_PATH", str(path / "broker.sock")))
    os.chmod(config, 0o600)
    return temporary, path


def main():
    assert command("--version").stdout.strip() == "dekopon-brokerd 0.133.0"
    capabilities = {
        "slack-history": "chat.slack.history.read",
        "slack-threads": "chat.slack.threads.read",
        "slack-roster": "chat.slack.members.read",
        "discord-history": "chat.discord.history.read",
        "slack-canvas-locate": "chat.slack.canvas.locate",
        "slack-canvas-read": "chat.slack.canvas.read",
    }
    for only, capability in capabilities.items():
        temporary, path = fixture()
        try:
            config = path / "broker.yaml"
            text = config.read_text()
            starts = sorted(text.index(f"      {name}:\n") for name in capabilities.values())
            own = text.index(f"      {capability}:\n")
            end = next((start for start in starts if start > own), len(text))
            text = text[:starts[0]] + text[own:end]
            if only.endswith("-history"):
                service = only.removesuffix("-history")
                credentials = {f"{only}-agent"}
                policy_prefixes = (f'@id("{only}-on-{service}")', f'@id("{only}-agent-secret")')
            else:
                credentials = {only, f"{only}-agent"}
                policy_prefixes = (f'@id("{only}-',)
            config.write_text("".join(
                line for line in text.splitlines(keepends=True)
                if "- drn:secret:chat/" not in line or line.strip().rpartition("/")[2] in credentials
            ).replace("        pick:\nprincipals:", "principals:"))
            secret_map = path / "secret-map.yaml"
            heading, *entries = secret_map.read_text().split("  - drn:")
            secret_map.write_text(heading + "".join(
                f"  - drn:{entry}" for entry in entries
                if entry.partition("\n")[0].rpartition("/")[2] in credentials
            ))
            policy = path / "policies.cedar"
            blocks = policy.read_text().strip().split("\n\n")
            policy.write_text("\n\n".join(
                block for block in blocks if block.startswith(policy_prefixes)
            ) + "\n")
            checked = command("check", config)
            assert checked.returncode == 0, (only, checked.stdout, checked.stderr)
            code, output = boot(config, ready=True)
            assert code == 0 and "broker_started" in output, (only, code, output)
            print(f"{only} alone: check={checked.returncode}, boot={code}")
        finally:
            temporary.cleanup()
    invalid_config = "broker configuration is not strict valid YAML/JSON"
    outside_destinations = "outside the entry's destinations"
    for defect, expected_error in (
        (None, None),
        ("unknown slot", invalid_config),
        ("metadata mismatch", invalid_config),
        ("credential destination", outside_destinations),
        ("agent credential destination", outside_destinations),
    ):
        temporary, path = fixture()
        try:
            config = path / "broker.yaml"
            if defect == "unknown slot":
                config.write_text(config.read_text().replace("conversation.thread", "conversation.unknown"))
            if defect == "metadata mismatch":
                config.write_text(config.read_text().replace("chat.slack.history.read:\n", "chat.slack.history.read:\n        effect: external-write\n"))
            if defect in ("credential destination", "agent credential destination"):
                credential = path / "secret-map.yaml"
                text = credential.read_text()
                if defect == "credential destination":
                    text = text.replace("destinations: [slack.com]", "destinations: [example.com]", 1)
                else:
                    start = text.index("  - drn: drn:secret:chat/discord-history-agent")
                    text = text[:start] + text[start:].replace("destinations: [discord.com]", "destinations: [example.com]", 1)
                credential.write_text(text)
            checked = command("check", config)
            check_text = checked.stdout + checked.stderr
            if defect is None:
                assert checked.returncode == 0, (defect, check_text)
            else:
                assert checked.returncode != 0, (defect, check_text)
            code, output = boot(config, ready=defect is None)
            if defect in ("unknown slot", "metadata mismatch"):
                invalid = "conversation.unknown" if defect == "unknown slot" else "effect: external-write"
                line = next(
                    index for index, row in enumerate(config.read_text().splitlines(), start=1)
                    if invalid in row
                )
                assert f"line {line}," in check_text and f"line {line}," in output, (check_text, output)
            if defect is None:
                assert code == 0 and "broker_started" in output, (code, output)
            else:
                assert code != 0 and expected_error in output, (defect, code, output)
                assert expected_error in check_text, (defect, check_text)
                if defect == "credential destination":
                    for diagnostic in (check_text, output):
                        assert "slack.com" in diagnostic and "drn:secret:chat/slack-history binding" in diagnostic, diagnostic
                if defect == "agent credential destination":
                    for diagnostic in (check_text, output):
                        assert "discord.com" in diagnostic and "drn:secret:chat/discord-history-agent binding" in diagnostic, diagnostic
            print(f"{defect or 'good config'}: check={checked.returncode}, boot={code}")
        finally:
            temporary.cleanup()


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, OSError, subprocess.TimeoutExpired) as error:
        print(f"broker fixture failed: {error}", file=sys.stderr)
        raise SystemExit(1)
