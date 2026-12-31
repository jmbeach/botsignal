#!/usr/bin/env python3
"""Run a check and keep a small signal file saying how it stands.

    scripts/checks.py tests          cargo nextest run             tests.signal  watch-tests.log
    scripts/checks.py lint           cargo fmt and cargo clippy    lint.signal   lint.log
    scripts/checks.py build          plain cargo clippy            build.signal  watch.log
    scripts/checks.py daemon         cargo run start, limited log  (no signal)   daemon.log
    scripts/checks.py source CHECK   print CHECK's current source fingerprint

A signal file holds only the current state: a run in progress, or the result of
the last one. It is replaced atomically, so a reader never sees half of it. The
log beside it holds the full output. Everything is written to the current
directory, which should be the worktree root.
"""

from __future__ import annotations

import fcntl
import hashlib
import json
import os
import re
import signal
import statistics
import subprocess
import sys
import threading
import xml.etree.ElementTree as ET
from collections import Counter
from datetime import datetime, timedelta
from pathlib import Path

JUNIT = Path("target/nextest/watch/junit.xml")
HISTORY_LENGTH = 5
MAX_MESSAGE = 300
MAX_NAMES = 10
STOP_SIGNALS = (signal.SIGTERM, signal.SIGINT, signal.SIGHUP)
DAEMON_LOG_BYTES = int(os.environ.get("DAEMON_LOG_BYTES", 10 * 1024 * 1024))

# For each check: what a signal calls it, its full log, and the files its result
# depends on. Keep the files in step with the `-w` flags in Makefile.toml.
CHECKS = {
    "tests": (
        "Tests",
        "watch-tests.log",
        [
            "src",
            "tests",
            "assets",
            "scripts",
            ".config",
            ".github/workflows/ci.yml",
            "Cargo.toml",
            "Cargo.lock",
            "rust-toolchain.toml",
        ],
    ),
    "lint": (
        "Lint",
        "lint.log",
        ["src", "tests", "assets", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml"],
    ),
    "build": (
        "Build",
        "watch.log",
        ["src", "assets", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml"],
    ),
}


class Interrupted(Exception):
    pass


class NoFingerprint(Exception):
    """Git couldn't list the source files."""


def stamp(when: datetime) -> str:
    return when.strftime("%Y-%m-%d %H:%M:%S")


def shorten(text: str) -> str:
    text = " ".join(text.split())
    return text if len(text) <= MAX_MESSAGE else text[:MAX_MESSAGE] + "..."


def plural(count: int, noun: str) -> str:
    return f"{count} {noun}" if count == 1 else f"{count} {noun}s"


def fingerprint(paths: list[str]) -> str:
    """Hash the contents of the files a check covers. Committing them doesn't change it."""
    command = ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *paths]
    try:
        listed = subprocess.run(command, capture_output=True)
    except OSError as error:
        raise NoFingerprint(f"could not run git: {error}") from error
    if listed.returncode != 0:
        message = listed.stderr.decode(errors="replace")
        raise NoFingerprint(shorten(message) or f"git exited with {listed.returncode}")
    digest = hashlib.sha256()
    for name in sorted(set(listed.stdout.split(b"\0")) - {b""}):
        try:
            content = Path(os.fsdecode(name)).read_bytes()
        except OSError:
            continue  # deleted but still in the index
        digest.update(name + b"\0" + hashlib.sha256(content).digest())
    return digest.hexdigest()[:10]


def show(text: str) -> None:
    """Copy text to the terminal, or stop doing so if nothing is reading it (`... | head`)."""
    if sys.stdout is None:
        return
    try:
        sys.stdout.write(text)
        sys.stdout.flush()
    except OSError:
        # Send the rest nowhere, including what Python flushes on exit.
        os.dup2(os.open(os.devnull, os.O_WRONLY), sys.stdout.fileno())


class Run:
    """One run of a check: its signal file, its log and the output it has parsed."""

    def __init__(self, check: str):
        # Nothing here can fail, so `check` can always report on the run.
        self.title, self.log_name, self.paths = CHECKS[check]
        self.signal = Path(f"{check}.signal")
        self.history = Path("target/checks") / f"{check}.json"
        self.lock_path = Path("target/checks") / f"{check}.lock"
        self.owns_files = False
        self.source = None
        self.source_line = "Source: unknown, because the run did not start."
        self.durations: list[float] = []
        self.expected = None
        self.emitting = threading.Lock()

    def start(self) -> None:
        self.take_files()
        self.started = datetime.now()
        try:
            self.source = fingerprint(self.paths)
            self.source_line = f"Source: {self.source}"
        except NoFingerprint as error:
            self.source_line = f"Source: unknown, so this may be stale. {error}"
        self.log = open(self.log_name, "w", encoding="utf-8")
        try:
            self.durations = [float(d) for d in json.loads(self.history.read_text())]
        except (OSError, ValueError, TypeError):
            pass
        if self.durations:
            self.expected = self.started + timedelta(seconds=statistics.median(self.durations))
        self.write_running()

    def take_files(self) -> None:
        """Wait for any other run of this check, which is using the same signal and log."""
        self.lock_path.parent.mkdir(parents=True, exist_ok=True)
        # Held until this process exits.
        self.lock_file = open(self.lock_path, "w")
        try:
            fcntl.flock(self.lock_file, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            show(f"Waiting for another run to finish. See {self.signal}.\n")
            fcntl.flock(self.lock_file, fcntl.LOCK_EX)
        self.owns_files = True

    # Signal file

    def write(self, *lines: str) -> None:
        text = "\n".join([*lines, self.source_line]) + "\n"
        temporary = Path(f".{self.signal}.{os.getpid()}.tmp")
        temporary.write_text(text, encoding="utf-8")
        os.replace(temporary, self.signal)

    def write_running(self, overdue: bool = False) -> None:
        if self.expected is None:
            when = "expected finish unknown (no recent runs)"
        elif not overdue and datetime.now() < self.expected:
            when = f"expected done about {self.expected:%H:%M:%S}"
        else:
            when = f"overdue: expected done about {self.expected:%H:%M:%S}"
        verb = "are" if self.title.endswith("s") else "is"
        self.write(f"{self.title} {verb} running. Started {stamp(self.started)}, {when}.")

    def write_failure(self, error: Exception) -> None:
        try:
            self.write(
                f"{self.title}: no result, because scripts/checks.py failed. This is not a pass. "
                f"Finished {stamp(datetime.now())}.",
                f"Error: {shorten(f'{type(error).__name__}: {error}')}",
                f"Next: fix that. {self.log_name} has any output from this run.",
            )
        except OSError:
            # No signal is better than an old one that may say the check passed.
            self.signal.unlink(missing_ok=True)

    def finish(self, headline: str, *details: str, completed: bool = True) -> None:
        # The result is in, so a stop arriving now must not replace it.
        for number in STOP_SIGNALS:
            signal.signal(number, signal.SIG_IGN)
        now = datetime.now()
        if completed:
            # Runs that stopped early would drag the estimate down, so they don't count.
            self.durations.append((now - self.started).total_seconds())
            self.history.parent.mkdir(parents=True, exist_ok=True)
            self.history.write_text(json.dumps(self.durations[-HISTORY_LENGTH:]))
        lines = [f"{headline} Finished {stamp(now)}.", *(d for d in details if d)]
        if self.source:
            try:
                if fingerprint(self.paths) != self.source:
                    lines.append(
                        "The source changed during this run, so rerun to cover the latest edit."
                    )
            except NoFingerprint as error:
                lines.append(f"Could not tell if the source changed during this run. {error}")
        # The signal goes last, so no later failure can replace the result.
        self.emit("".join(f"{line}\n" for line in lines))
        self.write(*lines)

    # Running commands

    def emit(self, text: str) -> None:
        with self.emitting:
            show(text)
            self.log.write(text)
            self.log.flush()

    def command(self, *argv: str) -> Output:
        """Run a command to the end, copying its output to the log and the terminal."""
        self.emit(f"$ {' '.join(argv)}\n")
        output = Output()
        process = subprocess.Popen(
            argv,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            encoding="utf-8",
            errors="replace",
        )

        failures = []

        def pump(stream):
            # Keep reading after a failure: a full pipe would block the command forever.
            for line in stream:
                try:
                    self.emit(output.read(line))
                except Exception as error:
                    failures.append(error)

        pumps = [threading.Thread(target=pump, args=[s]) for s in (process.stdout, process.stderr)]
        for thread in pumps:
            thread.start()
        try:
            if self.expected:
                try:
                    # The time may have passed since `start` wrote the signal.
                    left = (self.expected - datetime.now()).total_seconds()
                    process.wait(max(0, left))
                except subprocess.TimeoutExpired:
                    # Don't ask the clock again: it can differ slightly from the one
                    # `wait` uses, and this is the only update.
                    self.write_running(overdue=True)
            output.code = process.wait()
        except Interrupted:
            process.terminate()
            raise
        for thread in pumps:
            thread.join()
        if failures:
            raise failures[0]
        self.emit(f"exit code: {output.code}\n")
        return output


class Output:
    """What a command printed, with cargo's JSON messages parsed out."""

    def __init__(self):
        self.code = None
        self.lines: list[str] = []
        self.build_failed = False
        self.diagnostics: list[dict] = []
        self.seen = set()

    def read(self, line: str) -> str:
        """Take in one line and return the text to show for it."""
        message = None
        if line.startswith("{"):
            try:
                message = json.loads(line)
            except ValueError:
                pass  # ordinary output that happens to start with a brace
        if isinstance(message, dict) and "reason" in message:
            if message["reason"] == "build-finished":
                self.build_failed = not message["success"]
            if message["reason"] != "compiler-message":
                return ""
            return self.read_diagnostic(message["message"])
        self.lines.append(re.sub(r"\x1b\[[0-9;]*m", "", line).rstrip())
        return line

    def read_diagnostic(self, message: dict) -> str:
        span = next((s for s in message["spans"] if s["is_primary"]), None)
        code = (message["code"] or {}).get("code")
        where = f"{span['file_name']}:{span['line_start']}" if span else None
        # Each target that includes a file reports its problems again.
        key = (code, where, span and span["column_start"], message["message"])
        if key in self.seen:
            return ""
        self.seen.add(key)
        summary = span is None and re.match(
            r"aborting due to|\d+ warnings? emitted", message["message"]
        )
        if message["level"].startswith(("error", "warning")) and not summary:
            self.diagnostics.append(
                {
                    "error": message["level"].startswith("error"),
                    "code": code,
                    "where": where,
                    "message": message["message"],
                }
            )
        return message["rendered"] or ""

    def errors(self) -> list[dict]:
        return [d for d in self.diagnostics if d["error"]]

    def compile_errors(self) -> list[dict]:
        """Errors from the compiler itself. Lints have a name for a code, not E0123 or none."""
        return [d for d in self.errors() if not d["code"] or re.fullmatch(r"E\d+", d["code"])]

    def explanation(self) -> str:
        """The likeliest reason a command failed without a parsed problem."""
        for line in self.lines:
            if line.startswith("error"):
                return f"First error: {shorten(line)}"
        for line in reversed(self.lines):
            if line:
                return f"Last output: {shorten(line)}"
        return "It printed nothing."


def describe(problem: dict) -> str:
    parts = [problem["where"], problem["code"], problem["message"]]
    return shorten(": ".join(p for p in parts if p))


def by_lint(problems: list[dict]) -> str:
    counts = Counter(p["code"] or "other" for p in problems).most_common()
    shown = [f"{code} x{count}" for code, count in counts[:MAX_NAMES]]
    more = [f"{len(counts) - MAX_NAMES} more"] if len(counts) > MAX_NAMES else []
    return "By lint: " + ", ".join(shown + more)


def did_not_compile(run: Run, output: Output, extra: str = "") -> int:
    errors = output.compile_errors()
    count = f": {plural(len(errors), 'error')}" if errors else ""
    first = f"First error: {describe(errors[0])}" if errors else output.explanation()
    run.finish(
        f"Did not compile{count}.",
        first,
        extra,
        f"Next: fix the compile error. Full output: {run.log_name}",
        completed=False,
    )
    return 1


def broke(run: Run, what: str, output: Output) -> int:
    run.finish(
        f"{what} did not run properly (exit code {output.code}). This is not a pass.",
        output.explanation(),
        f"Next: fix the tool or its setup, not the code under test. Full output: {run.log_name}",
        completed=False,
    )
    return 1


def failed_test(case: ET.Element, failure: ET.Element) -> dict:
    text = failure.text or failure.get("message") or ""
    panic = re.search(r"panicked at (.+?):(\d+):\d+:\n(.*)", text, re.S)
    where, message = None, text or failure.get("type") or "no message"
    if panic:
        where, message = f"{panic[1]}:{panic[2]}", panic[3]
    message = re.split(r"\nnote: run with|\nstack backtrace:", message)[0]
    return {
        "name": case.get("name"),
        "where": where,
        "message": shorten(message),
        "timeout": failure.get("type") == "test timeout",
    }


def tests(run: Run) -> int:
    JUNIT.unlink(missing_ok=True)
    # The `watch` profile writes the JUnit report and keeps going after a failure.
    output = run.command(
        "cargo", "nextest", "run", "--profile", "watch", "--cargo-message-format", "json"
    )
    if output.build_failed:
        return did_not_compile(run, output)
    # 100 is nextest's exit code for "tests ran and some failed".
    if output.code not in (0, 100):
        return broke(run, "The test runner", output)

    cases = list(ET.parse(JUNIT).getroot().iter("testcase"))
    failures = []
    for case in cases:
        failure = case.find("failure")
        if failure is None:
            failure = case.find("error")
        if failure is not None:
            failures.append(failed_test(case, failure))
    if not cases or bool(failures) != (output.code == 100):
        raise ValueError(
            f"nextest exited with {output.code}, but its report has "
            f"{len(failures)} failures in {len(cases)} tests"
        )
    if not failures:
        run.finish(f"All tests passed ({len(cases)}).")
        return 0

    timeouts = sum(f["timeout"] for f in failures)
    if timeouts == len(failures):
        headline = f"{plural(timeouts, 'test')} timed out"
    else:
        headline = f"{plural(len(failures), 'test')} failed"
        if timeouts:
            headline += f" ({timeouts} timed out)"
    first, others = failures[0], [f["name"] for f in failures[1:]]
    also = ", ".join(others[:MAX_NAMES])
    if len(others) > MAX_NAMES:
        also += f", and {len(others) - MAX_NAMES} more"
    at = f" at {first['where']}" if first["where"] else ""
    look = f"read {first['where']}, then " if first["where"] else ""
    run.finish(
        f"{headline}, {len(cases) - len(failures)} passed.",
        f"First test failure: {first['name']}{at}: {first['message']}",
        f"Also failing: {also}" if others else "",
        f"Next: {look}rerun with `cargo nextest run {first['name']}`. Full output: {run.log_name}",
    )
    return 1


def lint(run: Run) -> int:
    fmt = run.command("cargo", "fmt", "--all", "--", "--check")
    clippy = run.command(
        "cargo", "clippy", "--all-targets", "--message-format=json", "--", "-D", "warnings"
    )
    diffs = (re.match(r"Diff in (.+?):\d+", line) for line in fmt.lines)
    unformatted = list(dict.fromkeys(os.path.relpath(d[1], os.getcwd()) for d in diffs if d))
    formatting = ""
    if unformatted:
        names = ", ".join(unformatted[:MAX_NAMES])
        if len(unformatted) > MAX_NAMES:
            names += f", and {len(unformatted) - MAX_NAMES} more"
        formatting = f"Needs `cargo fmt --all`: {names}"

    if clippy.compile_errors():
        return did_not_compile(run, clippy, formatting)
    problems = clippy.errors()
    if clippy.code != 0 and not problems:
        return broke(run, "cargo clippy", clippy)
    if fmt.code != 0 and not unformatted:
        return broke(run, "cargo fmt", fmt)
    if fmt.code == 0 and clippy.code == 0:
        run.finish("Lint passed.")
        return 0

    parts = []
    if problems:
        parts.append(plural(len(problems), "clippy problem"))
    if unformatted:
        parts.append(f"{plural(len(unformatted), 'file')} not formatted")
    run.finish(
        f"Lint failed: {', '.join(parts)}.",
        f"First problem: {describe(problems[0])}" if problems else "",
        by_lint(problems) if len(problems) > 1 else "",
        formatting,
        f"Next: fix these, then run `cargo make lint`. Full output: {run.log_name}",
    )
    return 1


def build(run: Run) -> int:
    output = run.command("cargo", "clippy", "--message-format=json")
    if output.compile_errors():
        return did_not_compile(run, output)
    errors = output.errors()
    if output.code != 0 and not errors:
        return broke(run, "cargo clippy", output)
    if errors:
        run.finish(
            f"Build failed: {plural(len(errors), 'clippy problem')}.",
            f"First problem: {describe(errors[0])}",
            by_lint(errors) if len(errors) > 1 else "",
            f"Next: fix these. Full output: {run.log_name}",
        )
        return 1
    warnings = output.diagnostics
    if not warnings:
        run.finish("Build passed.")
        return 0
    run.finish(
        f"Build passed with {plural(len(warnings), 'warning')}.",
        f"First warning: {describe(warnings[0])}",
        by_lint(warnings) if len(warnings) > 1 else "",
    )
    return 0


def daemon() -> int:
    """Run the daemon, keeping its output in daemon.log and, past the limit, daemon.log.1."""
    log = Path("daemon.log")

    def fresh():
        if log.exists():
            os.replace(log, "daemon.log.1")
        return open(log, "wb")

    process = subprocess.Popen(
        ["cargo", "run", "--color", "never", "start"],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
    )
    # Pass a stop on and keep copying, so the log includes the daemon's shutdown.
    for number in STOP_SIGNALS:
        signal.signal(number, lambda *_: process.terminate())
    out, size = fresh(), 0
    for line in process.stdout:
        if size and size + len(line) > DAEMON_LOG_BYTES:
            out.close()
            out, size = fresh(), 0
        out.write(line)
        out.flush()
        size += len(line)
        show(line.decode(errors="replace"))
    return process.wait()


def check(name: str) -> int:
    def interrupt(*_):
        raise Interrupted

    run = Run(name)
    for number in STOP_SIGNALS:
        signal.signal(number, interrupt)
    try:
        run.start()
        return {"tests": tests, "lint": lint, "build": build}[name](run)
    except Interrupted:
        if run.owns_files:
            run.write(f"{run.title} interrupted at {stamp(datetime.now())}. No result.")
        # The output threads may still be reading, so don't wait for them.
        os._exit(130)
    except Exception as error:
        run.write_failure(error)
        raise


def main(args: list[str]) -> int:
    if len(args) == 1 and args[0] in CHECKS:
        return check(args[0])
    if args == ["daemon"]:
        return daemon()
    if len(args) == 2 and args[0] == "source" and args[1] in CHECKS:
        try:
            print(fingerprint(CHECKS[args[1]][2]))
        except NoFingerprint as error:
            message = f"Can't fingerprint the source, so any signal may be stale. {error}"
            print(message, file=sys.stderr)
            return 1
        return 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
