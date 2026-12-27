# Security and deployment

FlyMail serves one mailbox. Treat the host, its local users and backups as part of the trust boundary.

- Keep the HTTP inbox and bearer API on loopback. Leave API_TOKEN empty unless needed. Grant only required permissions. Rotate any exposed token or password and restart the service.
- Keep the configuration, key, mailbox and backups private. Passwords and EML files are readable on disk. Use restricted file permissions and encrypted storage when appropriate.
- Run `postbox check` before restarting. It checks the configuration and TLS key pair. Verify hostname, expiry, chain, DNS, firewall and relay access separately.
- Public SMTP requires an explicit bind. Incoming STARTTLS is optional. Sender addresses and verification codes in mail are untrusted. Arrange filtering and monitoring before accepting internet mail.
- Keep systemd memory limits enabled and monitor disk capacity. Back up the mailbox and configuration before upgrades. Test restoration separately.

## Reporting a problem

Use private vulnerability reporting under the repository Security tab if available. Otherwise open an issue requesting a private contact without sensitive details. Include the version, OS and affected feature privately. Never attach real messages, credentials, session keys or unredacted configuration.

## Scope of checks

[Local tests](TESTS.md) cover selected protocol and authorization paths. The RustSec scan checks known advisories for Cargo.lock. The Node client has no third-party runtime dependencies. These checks do not cover the host OS, upstream relay, public network exposure or a full independent security assessment.
