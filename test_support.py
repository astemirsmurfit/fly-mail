"""Isolated fixtures for the FlyMail integration suites."""
import datetime
import ipaddress
import os
import pathlib
import sys
import tempfile
import urllib.request
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization as ser
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import NameOID

def cert(name, parent=None, signing=None):
    k = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    n = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, name)])
    t = datetime.datetime.now(datetime.timezone.utc)
    c = (x509.CertificateBuilder().subject_name(n).issuer_name(parent.subject if parent else n)
         .serial_number(x509.random_serial_number()).public_key(k.public_key())
         .not_valid_before(t-datetime.timedelta(days=1)).not_valid_after(t+datetime.timedelta(days=1))
         .add_extension(x509.BasicConstraints(ca=not parent, path_length=None), True)
         .add_extension(x509.SubjectAlternativeName([x509.DNSName(name), x509.IPAddress(ipaddress.ip_address("127.0.0.1"))]), False)
         .add_extension(x509.SubjectKeyIdentifier.from_public_key(k.public_key()),False)
         .add_extension(x509.AuthorityKeyIdentifier.from_issuer_public_key((signing or k).public_key()),False)
         .add_extension(x509.KeyUsage(True,False,True,False,False,not parent,not parent,False,False),True)
         .sign(signing or k, hashes.SHA256()))
    return c,k


def setup():
    if not __debug__:
        raise RuntimeError("Run without Python optimization so assertions are enabled")
    os.environ.pop("CREDENTIALS_DIRECTORY", None)
    urllib.request.install_opener(urllib.request.build_opener(urllib.request.ProxyHandler({})))
    exe = pathlib.Path(sys.argv[1]).resolve()
    tmp = tempfile.TemporaryDirectory()
    root = pathlib.Path(tmp.name)
    ca,ck = cert("Test")
    leaf,key = cert("localhost",ca,ck)
    (root/"ca.pem").write_bytes(ca.public_bytes(ser.Encoding.PEM))
    (root/"fullchain.pem").write_bytes(leaf.public_bytes(ser.Encoding.PEM))
    (root/"key.pem").write_bytes(key.private_bytes(ser.Encoding.PEM,ser.PrivateFormat.PKCS8,ser.NoEncryption()))
    return exe, tmp, root
