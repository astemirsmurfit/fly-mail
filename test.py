"""Local integration test. Requires Python, cryptography and psutil."""
import concurrent.futures, datetime, pathlib, poplib, psutil, smtplib, socket
import os, ssl, subprocess, sys, tempfile, threading, time
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization as ser
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import NameOID

socket.getaddrinfo_original=socket.getaddrinfo
socket.getaddrinfo=lambda host,port,*a,**k: socket.getaddrinfo_original("127.0.0.1" if host=="localhost" else host,port,*a,**k)
exe = pathlib.Path(sys.argv[1]).resolve()
tmp = tempfile.TemporaryDirectory()
root = pathlib.Path(tmp.name)
def cert(name, parent=None, signing=None):
    k = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    n = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, name)])
    t = datetime.datetime.now(datetime.timezone.utc)
    c = (x509.CertificateBuilder().subject_name(n).issuer_name(parent.subject if parent else n)
         .serial_number(x509.random_serial_number()).public_key(k.public_key())
         .not_valid_before(t-datetime.timedelta(days=1)).not_valid_after(t+datetime.timedelta(days=1))
         .add_extension(x509.BasicConstraints(ca=not parent, path_length=None), True)
         .add_extension(x509.SubjectAlternativeName([x509.DNSName(name)]), False)
         .add_extension(x509.SubjectKeyIdentifier.from_public_key(k.public_key()),False)
         .add_extension(x509.AuthorityKeyIdentifier.from_issuer_public_key((signing or k).public_key()),False)
         .add_extension(x509.KeyUsage(True,False,True,False,False,not parent,not parent,False,False),True)
         .sign(signing or k, hashes.SHA256()))
    return c,k
ca,ck = cert("Test")
leaf,key = cert("localhost",ca,ck)
(root/"ca.pem").write_bytes(ca.public_bytes(ser.Encoding.PEM))
(root/"fullchain.pem").write_bytes(leaf.public_bytes(ser.Encoding.PEM))
(root/"key.pem").write_bytes(key.private_bytes(ser.Encoding.PEM,ser.PrivateFormat.PKCS8,ser.NoEncryption()))
ctx = ssl.create_default_context(cafile=str(root/"ca.pem"))
server = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
server.load_cert_chain(root/"fullchain.pem",root/"key.pem")
listener = socket.create_server(("127.0.0.1",0))
received = []
def relay():
    with server.wrap_socket(listener.accept()[0],server_side=True) as s:
        f=s.makefile("rb")
        s.sendall(b"220 localhost\r\n")
        for cmd in f:
            if cmd.startswith(b"EHLO"): s.sendall(b"250-localhost\r\n250 AUTH PLAIN\r\n")
            elif cmd.startswith(b"AUTH PLAIN"): s.sendall(b"235 OK\r\n")
            elif cmd.startswith(b"QUIT"): s.sendall(b"221 Bye\r\n");break
            elif cmd.startswith(b"DATA"):
                s.sendall(b"354 Go\r\n")
                received.append(b"".join(iter(f.readline,b".\r\n")))
                s.sendall(b"250 OK\r\n")
            else: s.sendall(b"250 OK\r\n")
threading.Thread(target=relay,daemon=True).start()
addr="me@example.test"
pw=subprocess.check_output([exe,"password"],text=True).strip()
(root/"postbox.conf").write_text(f"""ADDRESS={addr}
PASSWORD={pw}
MX=127.0.0.1:0
SUBMIT=127.0.0.1:0
POP=127.0.0.1:0
RELAY_HOST=localhost
RELAY_PORT={listener.getsockname()[1]}
RELAY_USER=test
RELAY_PASSWORD=test
RELAY_CA=ca.pem
""")
def start():
    global p,mx,sub,pop
    p=subprocess.Popen([exe],env={**os.environ,"MALLOC_ARENA_MAX":"2"},cwd=root,stdout=subprocess.PIPE,text=True)
    mx,sub,pop=[int(p.stdout.readline().strip().split(":")[-1]) for _ in range(3)]
    assert "Ready" in p.stdout.readline()
def stop():
    p.terminate()
    p.wait()
def inbox():
    c=poplib.POP3_SSL("localhost",pop,context=ctx,timeout=10)
    c.user(addr)
    c.pass_(pw)
    return c
msg=b"Subject: Test\r\n\r\n.hello\r\n"
start()
try:
    with smtplib.SMTP_SSL("localhost",sub,context=ctx,timeout=10) as c:
        try:
            c.login(addr,"wrong")
            raise AssertionError("Invalid password accepted")
        except smtplib.SMTPAuthenticationError as err:
            assert err.smtp_code==535
    with smtplib.SMTP("localhost",mx,timeout=10) as c:
        c.ehlo()
        assert c.mail(addr,["SIZE=5242881"])[0]==552
        c.rset()
        c.starttls(context=ctx)
        c.ehlo()
        assert c.mail("a@example.test")[0]==250
        assert c.rcpt("other@example.test")[0]==550
        c.rset()
        c.sendmail("a@example.test",addr,msg)
    with smtplib.SMTP_SSL("localhost",sub,context=ctx,timeout=10) as c:
        c.ehlo()
        assert c.mail(addr)[0]==530
        c.login(addr,pw)
        assert c.mail("spoof@example.test")[0]==553
        c.sendmail(addr,"other@example.test",msg)
    assert received==[msg.replace(b".hello",b"..hello")],received
    stop()
    start()
    c=inbox()
    assert c.stat()==(1,len(msg))
    assert c.top(1,0)[1]==[b"Subject: Test", b""]
    assert c.top(1,1)[1]==c.retr(1)[1]
    uid=c.uidl(1)
    assert c.retr(1)[1][-1]==b".hello"
    c.dele(1)
    c.rset()
    c.quit()
    c=inbox()
    assert c.stat()[0]==1
    assert c.uidl(1)==uid
    c.dele(1)
    c.quit()
    proc=psutil.Process(p.pid)
    print("idle RSS MiB",proc.memory_info().rss/2**20)
    big=b"Subject: load\r\n\r\n"+(b"x"*998+b"\r\n")*5242
    # SMTP to a tagged address and retrieval of a UTF-8 service notification.
    notification="Subject: Verification\r\n\r\nВаш код 123456\r\n".encode()
    with smtplib.SMTP("localhost",mx,timeout=10) as c:
        c.sendmail("service@example.test","me+shop@example.test",notification)
    c=inbox()
    assert c.retr(1)[1][-1]=="Ваш код 123456".encode()
    c.dele(1)
    c.quit()
    c=poplib.POP3_SSL("localhost",pop,context=ctx,timeout=10)
    c.user(addr)
    try:
        c.pass_("wrong")
        raise AssertionError("Invalid POP login accepted")
    except poplib.error_proto:
        c.close()
    c=smtplib.SMTP("localhost",mx,timeout=10)
    try:
        c.ehlo()
        c.mail("service@example.test")
        c.rcpt(addr)
        assert c.docmd("DATA")[0]==354
        c.send(b"Subject: interrupted\r\n")
    finally:
        c.close()
    time.sleep(.25)
    assert not list((root/"mail").glob("*.part"))
    c=inbox()
    assert c.stat()==(0,0)
    c.quit()
    gate=threading.Barrier(12,timeout=30)
    def payload(i):
        return big.replace(b"load",f"{i:04d}".encode(),1)
    def send(i):
        with smtplib.SMTP("localhost",mx,timeout=30) as c:
            c.starttls(context=ctx)
            c.ehlo()
            c.mail("a@example.test")
            c.rcpt(addr)
            assert c.docmd("DATA")[0]==354
            c.send(payload(i))
            gate.wait()
            time.sleep(0.25)
            c.send(b".\r\n")
            assert c.getreply()[0]==250
    samples=[]
    for n in range(int(os.getenv("ROUNDS","5"))):
        with concurrent.futures.ThreadPoolExecutor(12) as pool:
            list(pool.map(send,range(12)))
        stored=list((root/"mail").glob("*.eml"))
        assert len(stored)==12
        seen=set()
        for path in stored:
            raw=path.read_bytes()
            ident=int(raw[9:13])
            assert raw==payload(ident), "Stored mail differs from submitted bytes"
            seen.add(ident)
        assert seen==set(range(12)), "Missing or duplicated messages"
        c=inbox()
        assert c.stat()==(12,12*len(big))
        for j in range(1,13):
            c.dele(j)
        c.quit()
        assert not list((root/"mail").glob("*.eml"))
        time.sleep(.15)
        samples.append(round(proc.memory_info().rss/2**20,2))
    print("RSS MiB after each round",samples)
    m=proc.memory_info()
    peak = m.peak_wset if hasattr(m,"peak_wset") else int(next(line.split()[1] for line in pathlib.Path(f"/proc/{p.pid}/status").read_text().splitlines() if line.startswith("VmHWM:")))*1024
    print("PASS byte comparison",len(samples)*12,"x",len(big),"bytes / peak RSS MiB",peak/2**20)
    assert peak < 768*2**20
finally:
    stop()
    tmp.cleanup()
