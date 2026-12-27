# Security and deployment

FlyMail serves one mailbox. Treat the host, its local users and backups as part of the trust boundary.

- Keep the HTTP inbox and bearer API on loopback. Leave API_TOKEN empty unless needed. Grant only required permissions. Rotate any exposed token or password and restart the service.
- Keep the configuration, TOTP seed, key, mailbox and backups private. EML files and legacy `PASSWORD` values are readable on disk; prefer `PASSWORD_HASH` for Argon2id storage. Use restricted file permissions and encrypted storage when appropriate.
- Run `postbox check` before restarting. It checks configuration, TLS key pairing and certificate expiry. `postbox doctor` also resolves the configured relay hostname. Verify certificate hostname and chain, firewall and relay access separately.
- Public SMTP requires an explicit bind. Incoming STARTTLS is optional. Sender addresses and verification codes in mail are untrusted. Arrange filtering and monitoring before accepting internet mail.
- Keep systemd memory limits enabled and monitor disk capacity. `postbox backup` archives the mailbox and retry queue; store the configuration and TLS private key in a separate protected backup. Stop FlyMail for a consistent backup. Test `postbox restore` separately.

## Reporting a problem

Use private vulnerability reporting under the repository Security tab if available. Otherwise open an issue requesting a private contact without sensitive details. Include the version, OS and affected feature privately. Never attach real messages, credentials, session keys or unredacted configuration.

## Scope of checks

[Local tests](TESTS.md) cover selected protocol and authorization paths. The RustSec scan checks known advisories for Cargo.lock. The Node client has no third-party runtime dependencies. These checks do not cover the host OS, upstream relay, public network exposure or a full independent security assessment.
