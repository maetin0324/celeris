import importlib.util
import signal
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location(
    "snapshot_db", Path(__file__).resolve().parents[1] / "snapshot_db.py")
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class SnapshotTests(unittest.TestCase):
    def test_concurrent_wal_write_keeps_original_snapshot(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "source #1.sqlite3"
            destination = Path(directory) / "copy.sqlite3"
            with sqlite3.connect(source) as writer:
                writer.execute("PRAGMA journal_mode=WAL")
                writer.execute("CREATE TABLE data (id INTEGER PRIMARY KEY, value BLOB)")
                writer.executemany("INSERT INTO data VALUES (?, zeroblob(4096))",
                                   [(i,) for i in range(600)])
                writer.commit()
                updates = []

                def progress(status, remaining, total):
                    if not updates:
                        self.assertGreater(remaining, 0)
                        writer.execute("DELETE FROM data WHERE id = 0")
                        writer.commit()
                        updates.append(True)

                module.snapshot(source, destination, progress=progress)
                self.assertEqual(updates, [True])
                self.assertEqual(writer.execute("SELECT count(*) FROM data").fetchone()[0], 599)
            writer.close()
            with sqlite3.connect(destination) as copy:
                self.assertEqual(copy.execute("SELECT count(*) FROM data").fetchone()[0], 600)
                self.assertEqual(copy.execute("PRAGMA integrity_check").fetchone()[0], "ok")
            copy.close()

    def test_missing_source_is_not_created(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "missing"
            with self.assertRaises(sqlite3.OperationalError):
                module.snapshot(source, Path(directory) / "copy")
            self.assertFalse(source.exists())


class BackupTests(unittest.TestCase):
    """--backup (ADR 2026-12-15-promote-backup-read-snapshot): DESTINATION is a checked copy or absent."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.source = Path(directory.name) / "live.sqlite3"
        self.backups = Path(directory.name) / "backups"
        self.backups.mkdir()
        self.final = self.backups / "20261215-172145-pre-9ac82755e996.sqlite3"
        self.writer = sqlite3.connect(self.source)
        self.addCleanup(self.writer.close)
        self.writer.execute("PRAGMA journal_mode=WAL")
        self.writer.execute("CREATE TABLE data (id INTEGER PRIMARY KEY, value BLOB)")
        self.writer.executemany("INSERT INTO data VALUES (?, zeroblob(4096))", [(i,) for i in range(1200)])
        self.writer.commit()

    def files(self):
        return sorted(path.name for path in self.backups.iterdir())

    def rows(self, path):
        copy = sqlite3.connect(f"file:{path}?mode=ro&immutable=1", uri=True)
        self.addCleanup(copy.close)
        return copy.execute("SELECT count(*) FROM data").fetchone()[0]

    def write_at_every_step(self, remaining_log):
        """A progress callback: another connection commits to the WAL between the first 8 steps."""
        def progress(_status, remaining, _total):
            if len(remaining_log) < 8:
                self.writer.execute("DELETE FROM data WHERE id = ?", (len(remaining_log),))
                self.writer.commit()
            remaining_log.append(remaining)
        return progress

    def damage(self):
        self.writer.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        with open(self.source, "r+b") as file:
            file.seek(4096 * 600)
            file.write(b"\xff" * 4096 * 4)

    def test_writes_at_every_step_do_not_restart_the_copy(self):
        remaining = []
        status = module.backup(self.source, self.final, progress=self.write_at_every_step(remaining))
        self.assertEqual(remaining, sorted(set(remaining), reverse=True))
        self.assertGreaterEqual(len(remaining), 4)
        self.assertEqual(self.files(), [self.final.name])
        self.assertEqual(self.rows(self.final), 1200)
        self.assertIsNone(module.integrity_problem(self.final))
        self.assertRegex(status, r"^ok: copied in [0-9.]+s, integrity_check ok in [0-9.]+s$")

    def test_control_the_copy_without_a_read_transaction_does_restart(self):
        # What `sqlite3 .backup` does: 100 pages per step and no open transaction between the steps.
        remaining = []
        source = sqlite3.connect(f"file:{self.source}?mode=ro", uri=True)
        target = sqlite3.connect(self.final)
        source.backup(target, pages=100, progress=self.write_at_every_step(remaining))
        target.close()
        source.close()
        self.assertNotEqual(remaining, sorted(set(remaining), reverse=True))
        self.assertEqual(self.rows(self.final), 1200 - 8)

    def test_a_failure_during_the_copy_leaves_no_file(self):
        def progress(_status, _remaining, _total):
            self.assertEqual([name for name in self.files() if name.endswith(".sqlite3")], [])
            self.assertIn(self.final.name + ".partial", self.files())
            raise OSError("disk trouble")

        with self.assertRaisesRegex(OSError, "disk trouble"):
            module.backup(self.source, self.final, progress=progress)
        self.assertEqual(self.files(), [])

    def test_a_damaged_copy_is_not_published_unless_asked(self):
        self.damage()
        with self.assertRaisesRegex(sqlite3.DatabaseError, "integrity_check of the copy is not ok"):
            module.backup(self.source, self.final)
        self.assertEqual(self.files(), [])
        self.assertRegex(module.backup(self.source, self.final, keep_damaged=True), r"^DAMAGED: .*not ok \(")
        self.assertEqual(self.files(), [self.final.name])

    def test_termination_signals_remove_the_unfinished_copy(self):
        # The default per-step callback is what lets the signal in; hold it there until the signal comes.
        child = """
import importlib.util, signal, sys
spec = importlib.util.spec_from_file_location("snapshot_db", sys.argv.pop(1))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
def hold(*_):
    print("holding", flush=True)
    signal.pause()
module._run_signal_handlers = hold
for signum in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):  # a background shell job inherits SIGINT ignored
    signal.signal(signum, signal.SIG_DFL)
module.main()
"""
        for signum in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
            with self.subTest(signum):
                process = subprocess.Popen(
                    [sys.executable, "-c", child, spec.origin, "--backup", self.source, self.final],
                    stdout=subprocess.PIPE, text=True)
                self.assertEqual(process.stdout.readline(), "holding\n")
                self.assertIn(self.final.name + ".partial", self.files())
                process.send_signal(signum)
                process.communicate()
                self.assertEqual(process.returncode, 128 + signum)
                self.assertEqual(self.files(), [])

    def test_an_unreadable_source_is_reported_in_one_line(self):
        self.writer.close()
        self.source.write_bytes(b"not a database file")
        result = subprocess.run([sys.executable, spec.origin, "--backup", self.source, self.final],
                                capture_output=True, text=True)
        self.assertEqual((result.returncode, result.stderr), (1, "DatabaseError: file is not a database\n"))
        self.assertEqual(self.files(), [])


if __name__ == "__main__":
    unittest.main()
