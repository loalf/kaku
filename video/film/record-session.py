#!/usr/bin/env python3
"""Records a real Claude Code session as terminal output with times.

Runs in session/, on the drawing without the weekly summary, and writes
session/session.json: [[seconds, text], ...]. It answers nothing: Claude may
edit that folder and run kaku; anything else is refused without asking.
"""
import codecs, fcntl, json, os, pathlib, pty, select, signal, struct, sys, termios, time

HERE = pathlib.Path(__file__).resolve().parent / "session"
COLS, ROWS = 92, 30
PROMPT = "Add a weekly summary screen to habits.kaku, using the components that are already there."
QUIET = 25  # seconds without output: it has finished

env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "VSCODE", "TERM_PROGRAM"))}
env.update(TERM="xterm-256color", COLORTERM="truecolor", LANG="en_GB.UTF-8")
pid, fd = pty.fork()
if pid == 0:
    os.chdir(HERE)
    os.execvpe("claude", ["claude", "--permission-mode", "dontAsk", "--strict-mcp-config", "--allowedTools",
                          "Edit", "Read", "Skill", "Bash(kaku *)", "mcp__kaku__kaku_draw", "--", PROMPT], env)
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", ROWS, COLS, 0, 0))
os.kill(pid, signal.SIGWINCH)
decode = codecs.getincrementaldecoder("utf-8")("replace").decode
out, t0, last = [], time.time(), time.time()
limit = float(sys.argv[1]) if len(sys.argv) > 1 else 420
while time.time() - t0 < limit and time.time() - last < QUIET:
    if select.select([fd], [], [], 0.5)[0]:
        try:
            data = os.read(fd, 65536)
        except OSError:
            break
        if not data:
            break
        last = time.time()
        out.append([round(last - t0, 3), decode(data)])
(HERE / "session.json").write_text(json.dumps({"cols": COLS, "rows": ROWS, "output": out}))
os.kill(pid, signal.SIGTERM)
print(f"{out[-1][0] if out else 0:.0f} s, {len(out)} writes")
