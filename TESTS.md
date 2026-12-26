**English** · [Русский](TESTS.ru.md)

# Testing FlyMail

Run `npm test` with Node.js 20+ to test the JavaScript client.

Use stable Rust, Python 3 and the Python packages `cryptography` and `psutil`. Run from the repository root. On Windows, substitute `python` and `.\target\release\postbox.exe`.

```bash
cargo test --release --locked
cargo clippy --release --locked --all-targets -- -D warnings
cargo build --release --locked
python3 test.py ./target/release/postbox
python3 test_web.py ./target/release/postbox
python3 test_api.py ./target/release/postbox
```

The tests use temporary directories, ephemeral loopback ports, temporary certificates and a mock relay. Allow at least 65 MiB of free disk space. The interrupted SMTP connection is intentional. Set `ROUNDS=10` to run ten batches of twelve concurrent deliveries.

The mail suite checks TLS, routing, relay restrictions, authentication, interrupted delivery, restart persistence and POP3 retrieval. The web suite checks one-time login, local sending, search, trash, restore, deletion and logout.

The first release passed the Windows integration suite with a peak working set of 11.48 MiB during 60 incoming transfers. The [audit snapshot](audit.json) covers the dependency versions at that point. Repeat with `cargo audit` after installing cargo-audit. These checks do not cover public delivery or sustained production traffic.
