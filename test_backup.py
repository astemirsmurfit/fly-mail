"""Check the stopped-server mailbox backup and restore commands."""
import tarfile
import subprocess
from test_support import Mailbox, setup

exe, tmp, root = setup()
archive = root / "mailbox.tar"
try:
    with Mailbox(exe, root) as box:
        assert box.call(
            "send", to="me+backup@example.test", subject="Backup test", body="Archive payload"
        )["ok"]
    result = subprocess.run(
        [exe, "backup", archive], cwd=root, capture_output=True, text=True
    )
    assert result.returncode == 0, (result.stdout, result.stderr)
    assert archive.is_file() and archive.stat().st_size > 0
    with tarfile.open(archive) as backup:
        assert "mail/lock" not in backup.getnames()

    exe2, tmp2, destination = setup()
    try:
        restored = Mailbox(exe2, destination)
        result = subprocess.run(
            [exe2, "restore", archive], cwd=destination, capture_output=True, text=True
        )
        assert result.returncode == 0, (result.stdout, result.stderr)
        with restored as box:
            item = box.call("list", folder="sent", q="backup")
            assert item["total"] == 1
            message_id = item["items"][0]["id"]
            assert "Archive payload" in box.call("read", id=message_id)["body"]
    finally:
        tmp2.cleanup()
    print("Backup and restore checks passed")
finally:
    tmp.cleanup()
