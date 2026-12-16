#!/usr/bin/env python3
import argparse
import base64
import fcntl
import json
import os
import pty
import re
import select
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
import uuid
from pathlib import Path

HERE = Path(__file__).resolve().parent
HARNESS = HERE.parents[2] / "tools/agent-harness"
sys.path.insert(0, str(HARNESS))
import isolate

PROBE = b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\"
REPORT = re.compile(rb"\x1b\]7501;([^\x07\x1b]*)(?:\x07|\x1b\\)")
STRIP = re.compile(rb"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|P[^\x1b]*\x1b\\|[()][0-9A-Za-z]|[=>78MDE])")
KEYS = {"esc": b"\x1b", "ctrl+c": b"\x03"}


class Agent:
    def __init__(self, argv, cwd, env, start):
        self.start, self.out, self.asked = start, bytearray(), 0
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            os.chdir(cwd)
            child = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "CODEX", "ANTHROPIC", "OPENAI", "KANNA", "TERM"))}
            child.update(env, TERM="xterm-ghostty")
            os.execvpe(argv[0], argv, child)
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))

    def pump(self, seconds):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            if not select.select([self.fd], [], [], 0.05)[0]:
                continue
            try:
                data = os.read(self.fd, 65536)
            except OSError:
                return
            if not data:
                return
            self.out += data
            if b"\x1b]7501;?" in data:
                os.write(self.fd, PROBE)
            if b"\x1b[6n" in data:
                os.write(self.fd, b"\x1b[40;1R")
            if b"\x1b[c" in data:
                os.write(self.fd, b"\x1b[?62;22c")
            for record in REPORT.findall(data):
                if record != b"?":
                    fields = dict(f.split(b"=", 1) for f in record.split(b":") if b"=" in f)
                    self.asked += fields.get(b"state") == b"blocked"
                    said = base64.b64decode(fields[b"msg"]).decode() if b"msg" in fields else None
                    print(f"  {time.monotonic() - self.start:6.2f}s report {fields.get(b'state', b'').decode()} kind={fields.get(b'kind', b'-').decode()} msg={said!r}", flush=True)

    def screen(self):
        return STRIP.sub(b"", bytes(self.out[-6000:])).decode(errors="replace")

    def until(self, pattern, seconds):
        end = time.monotonic() + seconds
        while time.monotonic() < end and not re.search(pattern, self.screen()):
            self.pump(0.2)

    def type(self, text):
        os.write(self.fd, text.encode())
        self.pump(0.5)
        os.write(self.fd, b"\r")


def measure(pid, root):
    rows = [line.split(None, 4) for line in subprocess.run(["ps", "-A", "-o", "pid=,ppid=,rss=,time=,command="], capture_output=True, text=True).stdout.splitlines()]
    procs = {int(r[0]): (int(r[1]), int(r[2]), r[3], r[4] if len(r) > 4 else "") for r in rows if len(r) >= 4}
    tree, grew = {pid}, True
    while grew:
        grew = False
        for p, (parent, *_rest) in procs.items():
            if parent in tree and p not in tree:
                tree.add(p)
                grew = True
    outside = {p for p, (_, _, _, command) in procs.items() if str(root) in command and p not in tree}
    for name, group in (("its tree", tree), ("started outside it", outside)):
        rss = sum(procs[p][1] for p in group if p in procs)
        print(f"  {name}: {len(group)} processes, {rss / 1024:.0f} MB resident")
        for p in sorted(group):
            if p in procs:
                print(f"    {p} {procs[p][1] / 1024:6.0f} MB  cpu {procs[p][2]}  {procs[p][3][:90]}")
    time.sleep(30)
    after = {int(r[0]): r[3] for r in (line.split(None, 4) for line in subprocess.run(["ps", "-A", "-o", "pid=,ppid=,rss=,time=,command="], capture_output=True, text=True).stdout.splitlines()) if len(r) >= 4}
    print("  cpu time after 30s more at the dialog:", ", ".join(f"{p} {after.get(p)}" for p in sorted(tree | outside) if p in after))
    for p in outside:
        try:
            os.kill(p, signal.SIGTERM)
        except ProcessLookupError:
            pass


def main():
    p = argparse.ArgumentParser(description="What an agent does with a dialog open: its report, a key, a hang-up, and its resume")
    p.add_argument("--agent", choices=["claude", "codex"], default="claude")
    p.add_argument("--turn", default="TOOL_TURN", help="the scenario rule the first message matches: TOOL_TURN (an approval), ASK_TURN (a question), INCIDENT_TURN")
    p.add_argument("--how", choices=["hang-up", "esc", "ctrl+c ctrl+c"], default="hang-up", help="how the agent is left: hung up, or the keys Kanna used to press")
    p.add_argument("--bypass", action="store_true", help="start the agent with its skip-permissions flag")
    p.add_argument("--settings", default="{}", help="claude settings.json keys, as JSON")
    p.add_argument("--note", help="resume with this as the first message")
    p.add_argument("--first", action="store_true", help="only the first turn: does it ask?")
    p.add_argument("--measure", action="store_true", help="at the dialog, the memory and CPU of the agent's process tree, and of what it started outside it")
    p.add_argument("--out", default=str(Path(tempfile.gettempdir()) / "agent-dialogs"), help="outside any repo, so claude asks nothing about its CLAUDE.md")
    a = p.parse_args()
    root = Path(a.out).resolve() / f"{a.agent}-{a.turn.lower()}-{a.how.replace(' ', '-')}"
    shutil.rmtree(root, ignore_errors=True)
    (root / "work").mkdir(parents=True)
    server = subprocess.Popen([sys.executable, str(HARNESS / "mock_server.py"), "--log", str(root / "mock.jsonl"), "--scenario", str(HERE / "scenario.json")], stdout=subprocess.PIPE, text=True)
    try:
        port = int(server.stdout.readline())
        env, args = isolate.configure(a.agent, root / "home", port, [str(root / "work")], json.loads(a.settings), ask=not a.bypass)
        real = shutil.which(a.agent)
        session = str(uuid.uuid4())
        flags = (["--dangerously-skip-permissions"] if a.agent == "claude" else ["--yolo"]) if a.bypass else []
        start = time.monotonic()
        print(f"{a.agent}: {a.turn}, then {a.how}")
        first = Agent([real] + args + flags + (["--session-id", session] if a.agent == "claude" else []), root / "work", env, start)
        first.until(r"❯|›", 40)
        first.pump(2)
        first.type(f"{a.turn} please")
        first.pump(10)
        if a.measure:
            measure(first.pid, root)
            os.killpg(os.getpgid(first.pid), signal.SIGHUP)
            return
        if a.first:
            print(f"  asked: {first.asked > 0}")
            return
        if a.how == "hang-up":
            os.kill(first.pid, signal.SIGHUP)
        else:
            for key in a.how.split():
                os.write(first.fd, KEYS[key])
                first.pump(0.6)
        first.pump(4)
        try:
            os.kill(first.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        if a.agent == "codex":
            rollout = next((root / "home/.codex/sessions").rglob("rollout-*.jsonl"))
            session = json.loads(rollout.open().readline())["payload"]["id"]
            resume = [real] + args + flags + ["resume", session]
        else:
            resume = [real] + args + flags + ["--resume", session] + ([a.note] if a.note else [])
        print("resumed:")
        again = Agent(resume, root / "work", env, start)
        again.until(r"❯|›|proceed", 40)
        again.pump(8)
        asked_again = again.asked > 0
        print(f"  asks again: {asked_again}")
        if a.agent == "claude" and not a.note and not asked_again:
            again.type("go on")
            again.pump(6)
        os.kill(again.pid, signal.SIGKILL)
        results = [r for line in (root / "mock.jsonl").open() for r in json.loads(line).get("results", [])]
        print(f"  its model got: {results[-1] if results else None!r}")
    finally:
        server.kill()
        for line in subprocess.run(["ps", "-A", "-o", "pid=,command="], capture_output=True, text=True).stdout.splitlines():
            pid, _, command = line.strip().partition(" ")
            if str(root) in command:
                try:
                    os.kill(int(pid), signal.SIGKILL)
                except ProcessLookupError:
                    pass


if __name__ == "__main__":
    main()
