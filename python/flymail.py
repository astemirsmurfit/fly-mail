"""Small, dependency-free Python client for the local FlyMail API."""
import base64
import json
import os
import urllib.error
import urllib.request


class FlyMailError(RuntimeError):
    def __init__(self, message, status, code=None, retryable=False):
        super().__init__(message)
        self.status = status
        self.code = code
        self.retryable = retryable


class FlyMail:
    def __init__(self, token=None, port=None, timeout=60):
        self.token = token or os.environ.get("FLY_MAIL_TOKEN", "")
        if len(self.token) != 64 or any(c not in "0123456789abcdefABCDEF" for c in self.token):
            raise ValueError("Set FLY_MAIL_TOKEN to a 64-character hexadecimal API token")
        self.port = int(port or os.environ.get("FLY_MAIL_PORT", "8787"))
        if not 1 <= self.port <= 65535:
            raise ValueError("Invalid FlyMail port")
        self.url = f"http://127.0.0.1:{self.port}/api/v1"
        self.timeout = timeout

    def _call(self, op, **fields):
        body = json.dumps({"op": op, **fields}).encode()
        request = urllib.request.Request(self.url, body, {
            "Authorization": "Bearer " + self.token,
            "Content-Type": "application/json",
        })
        try:
            with urllib.request.urlopen(request, timeout=self.timeout) as response:
                result = json.load(response)
        except urllib.error.HTTPError as error:
            try:
                data = json.load(error)
            except (ValueError, OSError):
                data = {}
            raise FlyMailError(data.get("error", "FlyMail request failed"), error.code,
                               data.get("code"), data.get("retryable", False)) from error
        return result

    def status(self): return self._call("status")
    def health(self): return self._call("health")
    def list(self, folder="inbox", q="", page=0): return self._call("list", folder=folder, q=q, page=page)
    def read(self, message_id): return self._call("read", id=message_id)
    def download(self, message_id): return base64.b64decode(self._call("download", id=message_id)["eml"])
    def attachment(self, message_id, part):
        item = self._call("attachment", id=message_id, part=part)
        item["data"] = base64.b64decode(item["data"])
        return item
    def flag(self, message_id, flag, on): return self._call("flag", id=message_id, flag=flag, on=on)
    def bulk_flag(self, ids, flag, on): return self._call("bulk_flag", ids=list(ids), flag=flag, on=on)
    def send(self, to, body, subject="", reply_to_id=None, attachments=None):
        return self._call("send", to=to, body=body, subject=subject,
                          reply_to_id=reply_to_id, attachments=attachments or [])
    def events(self): return self._call("events")
