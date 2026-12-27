**English** · [Русский](README.ru.md)

# FlyMail

Based on [externalprod/fly-mail](https://github.com/externalprod/fly-mail).

FlyMail is a single-mailbox server written in Rust. It receives SMTP mail, serves POP3 over TLS, and includes local webmail in the same binary. Incoming mail streams to disk. The server needs no separate database or JavaScript runtime.

[Ubuntu and WSL 2](Ubuntu.md) · [Windows](Windows.md) · [Tests](TESTS.md) · [Configure limits](LIMITS.md) · [API](API.md) · [GPL v2](LICENSE)

## Changes in 1.2.2

- Browser sign-in supports Argon2id password hashes, optional TOTP, IP-based attempt limits, active-session review and revoke-all. Login events include timestamps and source IPs.
- Webmail adds English and Russian labels, light and dark themes, Sent, multi-select actions, drafts, browser notifications, keyboard shortcuts, and attachment upload and download.
- The API supports separate scoped tokens, health, bulk flags, MIME attachment downloads and event history. A Python client and [OpenAPI schema](openapi.json) are included.
- Temporary SMTP rejections enter a persistent retry queue. `postbox status`, `postbox doctor`, `postbox backup` and `postbox restore` help with operations. TLS expiry is checked and warned about.
- Docker Compose and release workflows cover Linux x86_64, Linux ARM64, Windows, npm source archive and SHA-256 manifests.
- Existing plain `PASSWORD` settings remain accepted. To move to a hash, pipe the password to `postbox hash-password`, put the result in `PASSWORD_HASH`, and clear `PASSWORD`. Keep TOTP seeds and backups private.

### Importing existing mail

Use a stopped server and a private, local mail directory. Copy regular files with the lowercase .eml extension. For an unowned, nonempty directory verify the mailbox, set IMPORT_MAIL=yes for the first successful launch, then remove the setting. Never edit the directory while the server is running. An existing owner must match ADDRESS.

Non-native filenames are indexed at startup. The files keep their names and contents. Use the opaque IDs returned by list. Dates for these imports use file modification time. POP3 normalizes LF and missing final newlines to CRLF. A line may contain up to 2,046 bytes before the newline. Fix longer lines or stray CR in a separate copy before importing. Preserve the original filenames and adjacent .flags files when restoring. Renaming an imported file changes its identity.

## Previous delivery test · 1.2.0

| System | Delivered | Payload | Peak server memory |
| --- | ---: | ---: | ---: |
| Ubuntu 24.04 on WSL 2 | 120 / 120 | 599.9 MiB | 4.91 MiB |
| Windows x64 | 60 / 60 | 300.0 MiB | 11.86 MiB |

Twelve SMTP clients sent messages in parallel over STARTTLS. Each message was 5,242,017 bytes. The test compared every saved EML with the original bytes before deleting each batch via POP3S. Peaks cover the server process only. Memory use varies with workload, TLS and platform.

[Reproduce the measurements](TESTS.md) · [Security and deployment](SECURITY.md)

## Try it locally

With stable Rust, a C toolchain, Node.js 20+ and Python 3 installed, run the following in a fresh virtual environment. No domain or relay credentials are needed for the tests.

```sh
git clone https://github.com/astemirsmurfit/fly-mail.git
cd fly-mail
python3 -m pip install -r requirements-test.txt
python3 verify.py
```

For a persistent inbox, follow the [Ubuntu](Ubuntu.md) or [Windows](Windows.md) guide. Run the built `postbox check` command from the directory with your configuration and PEM files before starting the server. It validates configuration and TLS key pairing without opening sockets or creating a mailbox. The executable and service keep the name `postbox` for compatibility.

## What you can do

- Receive mail for `me@example.org` and tagged addresses such as `me+shop@example.org` in one inbox.
- Search subjects, senders and message text, star messages, archive them, and restore them from Trash.
- Preview headers with POP3 `TOP`, read text previews, copy detected verification codes, and download original EML files with attachments.
- Deliver mail locally or send through an authenticated SMTP relay over TLS.

## Node.js package

The `fly-mail` package includes the Rust source, CLI and a zero-dependency JavaScript client for Node.js 20+. Installing it runs no build scripts. Use the local tarball before registry publication.

```sh
npm install ./fly-mail-1.2.2.tgz
npx fly-mail --version
npx fly-mail init
```

The 1.2.2 release also includes a dependency-free Python SDK at `python/flymail.py`. For a container, copy the example config and TLS certificate/key into `data/`. Set `ADDRESS`, set `MX`, `SUBMIT`, `POP` and `WEB_BIND` to `0.0.0.0`, and keep the compose host web port on loopback. Give the data directory to UID 10001, then run `docker compose up -d --build`.

```sh
mkdir -p data
cp postbox.conf.example data/postbox.conf
# Edit data/postbox.conf and put fullchain.pem and key.pem in data/.
sudo chown -R 10001:10001 data
docker compose up -d --build
```

From a Git checkout, create the tarball with `npm pack`. After publication, the registry install command is `npm install fly-mail@1.2.2`.

### Run a server

The CLI builds from source with Cargo and a native C toolchain. Run in a private working directory. The init command creates `postbox.conf` with a random password and refuses to overwrite an existing file. Set your address, provide `fullchain.pem` and `key.pem`, then run `npx fly-mail check` followed by `npx fly-mail start`. Build artifacts go in `.fly-mail/target`. The [limits guide](LIMITS.md) lists the available settings.

### Connect to a running server

Only Node.js is required for the client. [Enable the API](API.md) with a dedicated token, which you can generate with `npx fly-mail token`. Set `FLY_MAIL_TOKEN` in your client environment. The optional `FLY_MAIL_PORT` defaults to 8787. Run `npx fly-mail status` or use the ES module.

```js
import { FlyMail } from 'fly-mail';

const mail = new FlyMail();
const { items } = await mail.list({ folder: 'unread' });
for (const message of items) {
  console.log(message.subject);
}
```

The client also provides `status()`, `read(id)`, `download(id)` returning a Buffer, `flag(id, flag, on)` and `send({ to, subject, body })`. It connects only to 127.0.0.1 and refuses redirects. API errors expose their HTTP status on `error.status` and the API fields `error.code` and `error.retryable`.

## Connect

Start with the [Ubuntu guide](Ubuntu.md) or [Windows guide](Windows.md). The [example configuration](postbox.conf.example) uses these listeners.

| Service | Address | Purpose |
| --- | --- | --- |
| SMTP | 127.0.0.1:2525 | Incoming mail with optional STARTTLS |
| Submission | 127.0.0.1:465 | Authenticated sending over TLS |
| POP3S | 127.0.0.1:995 | Mail client access over TLS |
| Webmail | [127.0.0.1:8787](http://127.0.0.1:8787/) | Local browser access |

The installer keeps SMTP on loopback. Set `MX=0.0.0.0:25` explicitly for public mail. Check the configuration before starting the service. Internet delivery requires a reachable mail host, inbound TCP port 25 and DNS records for the domain.

## Operating limits

Default limits are 768 MiB of process memory, 5 MiB per MIME message, 10,000 messages and 5 GiB of mail storage. FlyMail accepts one recipient per transaction and one authenticated POP3 session at a time. Archive and Trash are webmail labels. POP3 sees those messages until permanent deletion.

Keep webmail on loopback unless a protected reverse proxy or container port mapping is in place. Messages, credentials and private keys require protected storage. FlyMail has no built-in spam filter, inbound sender verification or IMAP. Set up filtering, monitoring and backups before public deployment.

## License

FlyMail source code is licensed under the [GNU General Public License, version 2 only](LICENSE) (`GPL-2.0-only`). Dependencies retain their own licenses.
