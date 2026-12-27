"""Check the stopped-server mailbox backup and restore commands."""
import subprocess
from test_support import Mailbox, setup

exe, tmp, root = setup()
archive = root / "mailbox.tar"
try:
    with Mailbox(exe, root) as box:
        assert box.call("send", to="me+backup@example.test", subject="Backup test", body="Archive payload")["ok"]
    subprocess.run([exe, "backup", archive], cwd=root, check=True, capture_output=True, text=True)
    assert archive.is_file() and archive.stat().st_size > 0

    exe2, tmp2, destination = setup()
    try:
        restored = Mailbox(exe2, destination)
        subprocess.run([exe2, "restore", archive], cwd=destination, check=True, capture_output=True, text=True)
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
