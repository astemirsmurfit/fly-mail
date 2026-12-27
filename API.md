# FlyMail local API v1

The API shares the loopback web listener. It is off by default. Keep it on your machine, since it uses plain HTTP. Use a server-side client without a browser Origin header. The webmail session API at `/api` is separate.

## Enable access

1. Generate a dedicated 64-character hexadecimal token with `postbox password`. Keep it different from the mailbox password.
2. Set `WEB_PORT=8787`, `API_TOKEN` and `API_PERMISSIONS=read` in the private `postbox.conf`. Add `flag`, `send` or `events` only when needed. Separate tokens with different permissions can be listed in `API_TOKENS=TOKEN:read;TOKEN:send,flag`.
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

Send a JSON object with `POST /api/v1`. The client must supply Content-Length. Maximum request size is 8 MiB. Success returns HTTP 200 and a JSON object. The full request schema is in [openapi.json](openapi.json).

| Request example | Result |
| --- | --- |
| `{"op":"status"}` or `{"op":"health"}` | Address, relay availability, effective permissions, configured limits, stored bytes and message count |
| `{"op":"list","folder":"inbox","q":"receipt","page":0}` | Up to 40 newest-first items, filtered total, inbox unread count and storage usage. Folders include `sent`. |
| `{"op":"read","id":"…"}` | Text preview, recipient, attachment names and sizes, and truncation flag. Does not mark as read |
| `{"op":"download","id":"…"}` | Original message in the Base64 field `eml` |
| `{"op":"attachment","id":"…","part":0}` | One MIME attachment as Base64 with its filename and content type |
| `{"op":"flag","id":"…","flag":"star","on":true}` | Updated flag bitmask. Requires `flag` |
| `{"op":"bulk_flag","ids":["…"],"flag":"read","on":true}` | Changes up to 40 flags in one request. Requires `flag` |
| `{"op":"send","to":"me+test@example.org","subject":"Hello","body":"Test","attachments":[]}` | `{"ok":true}` after local delivery or relay acceptance. Up to 10 attachments and 4 MiB total. Requires `send` |
| `{"op":"events"}` | Recent sign-in and session events, including source IPs. Requires `events` |

Use IDs returned in `items`. List fields are optional. Folders are `inbox`, `unread`, `star`, `archive`, `sent` and `trash`. Search matches the subject, name, sender address and up to the first MiB of message text. Page numbers start at zero. Flags are read (1), star (2), archive (4), trash (8) and sent (16). Permanent deletion is unavailable through this API.

## Message fields in 1.2.2

Treat IDs as opaque. Use the ID returned by list, including for imported messages. List items include `received_at` in Unix milliseconds. The list and read operations expose `envelope_from` and `envelope_to` when FlyMail's SMTP trace is present. An empty reverse path is an empty string. Missing trace fields are null. The read field `to` still comes from the MIME To header. Imported headers are untrusted. Never authorize an action based on these fields.

Read returns `reply_options` (up to 50 addresses from Reply-To, or From when absent) and `reply_to` (first option or null). The text preview uses up to the first MiB of MIME data and 100,000 characters. Attachment metadata may be incomplete when `attachments_partial` is true. Download returns the entire stored EML with its delivery headers.

Send accepts an optional `reply_to_id`. When that message has a usable Message-ID, the server adds In-Reply-To and References. Supply the chosen recipient explicitly in `to`. The Node client accepts the same field in send.

## Errors

The JSON response includes a human-readable `error`, a stable `code` and a boolean `retryable`. If the relay explicitly rejects a send temporarily, FlyMail queues it for retry and returns `queued: true`. If a connection breaks during delivery, check delivery before resending.

| Status | Code | Meaning |
| --- | --- | --- |
| 400 | invalid_request | Invalid parameters, headers or JSON |
| 401, 403 | unauthorized, forbidden | Check the dedicated token, permissions and client origin |
| 404 | api_disabled, message_not_found | Enable the API or refresh the message list |
| 409 | mailbox_full | Free storage or increase the message or byte quota |
| 411, 413, 415 | length_required, payload_too_large, unsupported_media_type | Correct the HTTP request |
| 422 | invalid_message, relay_disabled | Correct the message or configure the relay |
| 422 | relay_rejected, queue_full | Permanent SMTP rejection or a full local retry queue |
| 422, 503 | delivery_unknown | The relay or local disk did not confirm the final result |
| 503 | storage_error | Mailbox I/O failed. Inspect disk and file permissions |
| 500 | operation_failed | Unexpected processing error |
