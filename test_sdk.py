"""Exercise the dependency-free Python client against a local fake API."""
import base64
import json
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from python.flymail import FlyMail, FlyMailError


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        assert self.path == "/api/v1"
        assert self.headers["Authorization"] == "Bearer " + "a" * 64
        value = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if value["op"] == "attachment":
            result = {"name": "hello.txt", "content_type": "text/plain", "data": base64.b64encode(b"hello").decode()}
        elif value["op"] == "download":
            result = {"eml": base64.b64encode(b"Subject: hi\r\n\r\nhello").decode()}
        elif value["op"] == "flag":
            result = {"flags": 2}
        elif value["op"] == "send":
            result = {"ok": True, "queued": False}
        elif value["op"] == "failure":
            self.send_response(403)
            self.end_headers()
            self.wfile.write(b'{"error":"forbidden","code":"forbidden"}')
            return
        else:
            result = {"op": value["op"]}
        data = json.dumps(result).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_):
        pass


server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
thread = threading.Thread(target=server.serve_forever, daemon=True)
thread.start()
try:
    client = FlyMail("a" * 64, server.server_port)
    assert client.status()["op"] == "status"
    assert client.health()["op"] == "health"
    assert client.list(folder="sent")["op"] == "list"
    assert client.download("id").startswith(b"Subject:")
    assert client.attachment("id", 0)["data"] == b"hello"
    assert client.flag("id", "star", True)["flags"] == 2
    assert client.bulk_flag(["id"], "read", True)["op"] == "bulk_flag"
    assert client.send("me@example.test", "hello")["ok"]
    try:
        client._call("failure")
        raise AssertionError("expected a structured API error")
    except FlyMailError as error:
        assert error.status == 403 and error.code == "forbidden"
finally:
    server.shutdown()
    thread.join()
    server.server_close()
print("Python SDK checks passed")
