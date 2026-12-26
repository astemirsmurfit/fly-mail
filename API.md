# FlyMail local API v1

The API shares the loopback web listener. It is off by default. Keep it on your machine, since it uses plain HTTP. Use a server-side client without a browser Origin header. The webmail session API at `/api` is separate.

## Enable access

1. Generate a new 64-character hexadecimal token with `postbox password`. Use a different value from the mailbox password.
2. Set `WEB_PORT=8787`, `API_TOKEN` and `API_PERMISSIONS=read` in the private `postbox.conf`. Add `flag` or `send` as comma-separated permissions only when needed. Every valid token can read the entire mailbox.
3. Restart FlyMail. Replace the token and restart to revoke it. An empty token disables the API.

A local example with Python 3 uses a hidden prompt to keep the token out of command history.

```python
import getpass, json, urllib.request

token = getpass.getpass("FlyMail API token ")
def call(op, **fields):
    req = urllib.request.Request(
        "http://127.0.0.1:8787/api/v1",
        data=json.dumps(dict(op=op, **fields)).encode(),
        headers={"Authorization": "Bearer " + token, "Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=15) as result:
        return json.load(result)

print(call("status"))
print(call("list", folder="unread", page=0))
```

## Operations

Send a JSON object with `POST /api/v1`. The client must supply Content-Length. Maximum request size is 256 KiB. Success returns HTTP 200 and a JSON object.

| Request example | Result |
| --- | --- |
| `{"op":"status"}` | Address, relay availability, effective permissions, configured limits, stored bytes and message count |
| `{"op":"list","folder":"inbox","q":"receipt","page":0}` | Up to 40 newest-first items, filtered total, inbox unread count and storage usage |
| `{"op":"read","id":"…"}` | Text preview, recipient, attachment count and truncation flag. Does not mark as read |
| `{"op":"download","id":"…"}` | Original message in the Base64 field `eml` |
| `{"op":"flag","id":"…","flag":"star","on":true}` | Updated flag bitmask. Requires `flag` |
| `{"op":"send","to":"me+test@example.org","subject":"Hello","body":"Test"}` | `{"ok":true}` after local delivery or relay acceptance. Requires `send` |

Use IDs returned in `items`. List fields are optional. Folders are `inbox`, `unread`, `star`, `archive` and `trash`. Search matches the subject, name and sender address. Page numbers start at zero. Flags are read (1), star (2), archive (4) and trash (8). Permanent deletion is unavailable through this API.

Errors include a JSON `error` string. Status codes include 400 for invalid parameters, 401 for a missing or invalid token, 403 for denied access, 404 for a disabled API or missing message, 411 for a missing length, 413 for a large request, 415 for an unsupported media type, 422 for rejected input or relay errors and 500 for processing failures. Check delivery before retrying a send after an ambiguous failure.
