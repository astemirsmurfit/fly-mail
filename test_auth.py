"""Exercise the hash CLI, Argon2id sign-in and TOTP-protected browser login."""
import hashlib
import hmac
import json
import os
import subprocess
import time
import urllib.error
import urllib.request
from test_support import setup

exe, tmp, root = setup()
password = "correct horse battery staple"
secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
try:
    hashed = subprocess.check_output([exe, "hash-password"], input=(password + "\n").encode(), cwd=root, text=False).decode().strip()
    assert hashed.startswith("$argon2id$")
    (root / "postbox.conf").write_text(f"""ADDRESS=me@example.test
PASSWORD=
PASSWORD_HASH={hashed}
TOTP_SECRET={secret}
MX=127.0.0.1:0
SUBMIT=127.0.0.1:0
POP=127.0.0.1:0
WEB_PORT=0
WEB_BIND=0.0.0.0
""")
    subprocess.run([exe, "check"], cwd=root, check=True, capture_output=True, text=True)
    process = subprocess.Popen([exe], cwd=root, stdout=subprocess.PIPE, text=True,
                               env={**os.environ, "MALLOC_ARENA_MAX": "2"})
    try:
        for _ in range(3):
            process.stdout.readline()
        url = process.stdout.readline().strip().split()[1]
        process.stdout.readline()

        def login(code):
            body = json.dumps({"op":"login","password":password,"totp":code}).encode()
            req = urllib.request.Request(url + "/api", body, {"Content-Type":"application/json", "Origin":url})
            try:
                with urllib.request.urlopen(req, timeout=10) as response:
                    return response.status, json.load(response)
            except urllib.error.HTTPError as error:
                return error.code, json.load(error)

        assert login("")[0] == 401
        now = int(time.time()) // 30
        digest = hmac.new(__import__("base64").b32decode(secret), now.to_bytes(8, "big"), hashlib.sha1).digest()
        offset = digest[-1] & 15
        number = int.from_bytes(digest[offset:offset+4], "big") & 0x7fffffff
        otp = f"{number % 1_000_000:06d}"
        status, result = login(otp)
        assert status == 200 and len(result["key"]) == 64
    finally:
        process.terminate()
        process.wait(timeout=10)
    print("Password hash and TOTP checks passed")
finally:
    tmp.cleanup()
