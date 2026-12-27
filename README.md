**English** · [Русский](README.ru.md)

# FlyMail

FlyMail is a single-mailbox server written in Rust. It receives SMTP mail, serves POP3 over TLS, and includes local webmail in the same binary. Incoming mail streams to disk. The server needs no separate database or JavaScript runtime.

[Ubuntu and WSL 2](Ubuntu.md) · [Windows](Windows.md) · [Tests](TESTS.md) · [Configure limits](LIMITS.md) · [API](API.md) · [GPL v2](LICENSE)

## What you can do

- Receive mail for `me@example.org` and tagged addresses such as `me+shop@example.org` in one inbox.
- Search subjects and senders, star messages, archive them, and restore them from Trash.
- Read text previews, copy detected verification codes, and download original EML files with attachments.
- Deliver mail locally or send through an authenticated SMTP relay over TLS.

## Node.js package

The `fly-mail` package includes the Rust source, CLI and a zero-dependency JavaScript client for Node.js 20+. Installing it runs no build scripts. Use the local tarball before registry publication.

```sh
npm install ./fly-mail-1.2.0.tgz
npx fly-mail --version
npx fly-mail init
```

From a Git checkout, create the tarball with `npm pack`. After publication, the registry install command is `npm install fly-mail@1.2.0`.

### Run a server

The CLI builds from source with Cargo and a native C toolchain. Run in a private working directory. The init command creates `postbox.conf` with a random password and refuses to overwrite an existing file. Set your address, provide `fullchain.pem` and `key.pem`, then run `npx fly-mail start`. Build artifacts go in `.fly-mail/target`. The [limits guide](LIMITS.md) lists the available settings.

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

The client also provides `status()`, `read(id)`, `download(id)` returning a Buffer, `flag(id, flag, on)` and `send({ to, subject, body })`. It connects only to 127.0.0.1 and refuses redirects. API errors expose their HTTP status on `error.status`.

## Build and test

Install [stable Rust](https://rustup.rs/) and a native C toolchain. Access to this private repository requires GitHub authentication.

```sh
git clone https://github.com/externalprod/fly-mail.git
cd fly-mail
cargo build --release --locked
cargo test --release --locked
```

The executable is `target/release/postbox` on Linux and `target\release\postbox.exe` on Windows. The package and service retain their original name for compatibility. See [test instructions](TESTS.md) for a local run with temporary certificates and a simulated relay.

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

Keep webmail on loopback. Messages, credentials and private keys require protected storage. FlyMail has no built-in spam filter, inbound sender verification, IMAP or outbound retry queue. Set up filtering, monitoring and backups before public deployment.

## License

FlyMail source code is licensed under the [GNU General Public License, version 2 only](LICENSE) (`GPL-2.0-only`). Dependencies retain their own licenses.
