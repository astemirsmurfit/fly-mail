"""Run in the package directory with Python and cryptography installed."""
import pathlib, json, urllib.request, urllib.error, subprocess, sys, os, time
source=pathlib.Path(__file__).with_name("test.py").read_text(encoding="utf-8")
exec(source[:source.index("listener =")])
import secrets
key=secrets.token_hex(32)
(root/"web.once").write_text(key)
(root/"postbox.conf").write_text(f"""ADDRESS=test@example.test
PASSWORD={secrets.token_hex(32)}
MX=127.0.0.1:0
POP=127.0.0.1:0
SUBMIT=127.0.0.1:0
WEB_PORT=0
""")
p=subprocess.Popen([exe],cwd=root,stdout=subprocess.PIPE,text=True,env={**os.environ,"MALLOC_ARENA_MAX":"2"})
try:
    for _ in range(3):p.stdout.readline()
    url=p.stdout.readline().strip().split()[1]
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
    api("list",401)
    token=api("login",code=key)["key"]
    api("login",401,code=key)
    assert api("send",to="test+shop@example.test",subject="Код",body="Ваш код 458932")["ok"]
    assert "error" in api("send",to="external@example.test",body="Test")
    item=api("list",q="код")["items"][0]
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
    print("Web checks passed")
finally:
    p.terminate()
    p.wait()
    tmp.cleanup()
