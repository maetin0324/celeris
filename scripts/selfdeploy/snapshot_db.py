#!/usr/bin/env python3
"""Copy a read-only SQLite snapshot without restarting on concurrent WAL writes.

Plain form (verify.sh): a scratch copy in staging.
--backup (promote.sh, rollback.sh): DESTINATION appears only once the copy is complete and checked
(ADR 2026-12-15-promote-backup-read-snapshot).
"""
import argparse
import signal
import sqlite3
import sys
import time
from pathlib import Path


def snapshot(source, destination, *, progress=None):
    uri = Path(source).resolve().as_uri() + "?mode=ro"
    src = sqlite3.connect(uri, uri=True)
    try:
        src.execute("BEGIN")
        src.execute("SELECT count(*) FROM sqlite_schema").fetchone()
        dst = sqlite3.connect(destination)
        try:
            src.backup(dst, pages=256, progress=progress)
        finally:
            dst.close()
    finally:
        src.close()


def integrity_problem(path):
    """None if PRAGMA integrity_check says ok, else its first lines."""
    # immutable: a plain open of this WAL-mode copy would leave -wal and -shm files beside it.
    uri = Path(path).resolve().as_uri() + "?mode=ro&immutable=1"
    conn = sqlite3.connect(uri, uri=True)
    try:
        rows = [row[0] for row in conn.execute("PRAGMA integrity_check")]
    except sqlite3.DatabaseError as error:
        return str(error)
    finally:
        conn.close()
    return None if rows == ["ok"] else "; ".join(rows[:5])


def _run_signal_handlers(*_):
    """A pending Python signal handler runs only in Python code: give it one call per copy step."""


def backup(source, destination, *, keep_damaged=False, progress=None):
    """Copy to DESTINATION.partial, check it, then rename. Any failure leaves neither file."""
    partial = Path(f"{destination}.partial")
    try:
        started = time.monotonic()
        snapshot(source, partial, progress=progress or _run_signal_handlers)
        copied = time.monotonic()
        problem = integrity_problem(partial)
        checked = time.monotonic()
        if problem is not None and not keep_damaged:
            raise sqlite3.DatabaseError(f"integrity_check of the copy is not ok: {problem}")
        partial.rename(destination)
    except BaseException:
        for suffix in ("", "-journal", "-wal", "-shm"):
            Path(f"{partial}{suffix}").unlink(missing_ok=True)
        raise
    status, result = ("ok", "ok") if problem is None else ("DAMAGED", f"not ok ({problem})")
    return f"{status}: copied in {copied - started:.1f}s, integrity_check {result} in {checked - copied:.1f}s"


def _exit_on_signal(signum, _frame):
    raise SystemExit(128 + signum)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--backup", action="store_true", help="check the copy and publish it atomically")
    parser.add_argument("--keep-damaged", action="store_true",
                        help="with --backup: publish the copy even if integrity_check is not ok")
    parser.add_argument("source")
    parser.add_argument("destination")
    args = parser.parse_args(argv)
    if not args.backup:
        if args.keep_damaged:
            parser.error("--keep-damaged needs --backup")
        snapshot(args.source, args.destination)
        return
    for signum in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        if signal.getsignal(signum) is not signal.SIG_IGN:  # e.g. nohup
            signal.signal(signum, _exit_on_signal)
    try:
        print(backup(args.source, args.destination, keep_damaged=args.keep_damaged))
    except (OSError, sqlite3.Error) as error:
        sys.exit(f"{type(error).__name__}: {error}")


if __name__ == "__main__":
    main()
