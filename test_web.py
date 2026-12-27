"""Run in the package directory with Python and cryptography installed."""
import pathlib, json, urllib.request, urllib.error, subprocess, sys, os, time
import smtplib
from test_support import setup

exe, tmp, root = setup()
import secrets
key=secrets.token_hex(32)
(root/"web.once").write_text(key)
(root/"postbox.conf").write_text(f"""ADDRESS=test@example.test
PASSWORD={secrets.token_hex(32)}
MX=127.0.0.1:0
POP=127.0.0.1:0
SUBMIT=127.0.0.1:0
WEB_PORT=0
MEMORY_MIB=512
MESSAGE_MIB=1
MAILBOX_MIB=2
MAX_MESSAGES=1
""")
check=subprocess.run([exe,"check"],cwd=root,capture_output=True,text=True,check=True)
assert "512 MiB" in check.stdout and not (root/"mail").exists()
assert (root/"web.once").exists()
p=subprocess.Popen([exe],cwd=root,stdout=subprocess.PIPE,text=True,env={**os.environ,"MALLOC_ARENA_MAX":"2"})
try:
    mx=int(p.stdout.readline().strip().split(":")[-1])
    for _ in range(2):p.stdout.readline()
    url=p.stdout.readline().strip().split()[1]
    assert "512 MiB" in p.stdout.readline()
    with smtplib.SMTP("127.0.0.1",mx,timeout=10) as smtp:
        smtp.ehlo()
        assert smtp.esmtp_features["size"]=="1048576"
        assert smtp.mail("site@example.test",["SIZE=1048577"])[0]==552
    token=""
    def api(op,status=200,**opts):
        data=json.dumps(dict(op=op,**opts)).encode()
        req=urllib.request.Request(url+"/api",data,{"Content-Type":"application/json","X-Session":token,"Origin":url})
        try:
            with urllib.request.urlopen(req,timeout=10) as r:
                assert status==r.status
                return json.load(r)
        except urllib.error.HTTPError as e:
            assert e.code==status
    with urllib.request.urlopen(url,timeout=10) as response:
        assert response.headers["Cache-Control"]=="no-store"
        assert response.headers["X-Frame-Options"]=="DENY"
        assert "frame-ancestors 'none'" in response.headers["Content-Security-Policy"]
    api("list",401)
    stale=time.time()-90
    os.utime(root/"web.once",(stale,stale))
    api("login",401,code=key)
    (root/"web.once").write_text(key)
    token=api("login",code=key)["key"]
    assert not (root/"web.once").exists()
    assert api("sessions")["items"][0]["ip"] in ("127.0.0.1", "::1")
    api("login",401,code=key)
    assert api("send",to="test+shop@example.test",subject="Код",body="Ваш код 458932")["ok"]
    assert "error" in api("send",to="external@example.test",body="Test")
    item=api("list",q="код")["items"][0]
    assert api("list")["quota"]==2097152
    assert "error" in api("send",to="test@example.test",body="Full mailbox")
    mid=item["id"]
    assert "458932" in api("read",id=mid)["body"]
    assert "error" in api("purge",id=mid)
    for val in [True,False,True]:
        api("flag",flag="trash",id=mid,on=val)
        assert api("list",folder="trash")["total"]==int(val)
        assert api("list")["total"]==int(not val)
    assert api("purge",id=mid)["ok"]
    assert api("list",folder="trash")["total"]==0
    api("logout")
    api("list",401)
    for _ in range(7):
        api("login",401,code="bad")
    api("login",429,code="bad")
    print("Web checks passed")
finally:
    p.terminate()
    p.wait()
    tmp.cleanup()
