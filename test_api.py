"""Run against a temporary mailbox. No external servers are contacted."""
import base64
import json
import pathlib
import secrets
import urllib.error
import urllib.request

source = pathlib.Path(__file__).with_name("test.py").read_text(encoding="utf-8")
exec(source[:source.index("listener =")])
secret = secrets.token_hex(32)
password = secrets.token_hex(32)


def check(enabled, permissions):
    (root / "postbox.conf").write_text(f"""ADDRESS=test@example.test
PASSWORD={password}
MX=127.0.0.1:0
POP=127.0.0.1:0
SUBMIT=127.0.0.1:0
WEB_PORT=0
API_TOKEN={secret if enabled else ""}
API_PERMISSIONS={permissions}
""")
    p = subprocess.Popen([exe], cwd=root, stdout=subprocess.PIPE, text=True,
                         env={**os.environ, "MALLOC_ARENA_MAX": "2"})
    try:
        for _ in range(3):
            p.stdout.readline()
        url = p.stdout.readline().strip().split()[1]
        assert "Ready" in p.stdout.readline()

        def call(op, status=200, token=secret, origin=False, **fields):
            headers = {"Content-Type": "application/json", "Authorization": "Bearer " + token}
            if origin:
                headers["Origin"] = url
            req = urllib.request.Request(url + "/api/v1", json.dumps(dict(op=op, **fields)).encode(), headers)
            try:
                response = urllib.request.urlopen(req, timeout=10)
            except urllib.error.HTTPError as error:
                response = error
            with response:
                assert response.status == status, (op, response.status, status)
                result = json.load(response)
                assert secret not in str(result) and password not in str(result)
                return result

        if not enabled:
            call("status", 404)
            return
        call("status", 401, token=password)
        call("status", 403, origin=True)
        call("list", 400, page=-1)
        call("purge", 400)
        assert call("status")["version"] == 1
        if not permissions:
            call("send", 403)
            call("flag", 403)
            return
        assert call("send", to="test+api@example.test", subject="Hello", body="Integration test")["ok"]
        mid = call("list", q="hello")["items"][0]["id"]
        assert "Integration test" in call("read", id=mid)["body"]
        assert b"Hello" in base64.b64decode(call("download", id=mid)["eml"])
        call("flag", id=mid, flag="star", on=True)
        assert call("list", folder="star")["total"] == 1
        call("send", 422, to="external@example.test", body="Relay disabled")
    finally:
        p.terminate()
        p.wait()


try:
    check(False, "")
    check(True, "")
    check(True, "read,flag,send")
    print("API checks passed")
finally:
    tmp.cleanup()
