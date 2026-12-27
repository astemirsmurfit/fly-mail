**English** · [Русский](Ubuntu.ru.md)

# FlyMail on Ubuntu 24.04 and WSL 2

The installer targets a fresh x86-64 system with systemd. For an existing installation, back up the mailbox and configuration before changing binaries. The installer refuses to overwrite an existing deployment.

## Install from source

Install stable Rust, Cargo, build-essential and OpenSSL. Run from the repository root.

```bash
cargo build --release --locked
install -m 755 target/release/postbox ./postbox
sudo bash install.sh
sudoedit /etc/postbox/postbox.conf
```

The installer generates a password and leaves the service stopped. Save the password securely and set `ADDRESS` before first use. The installer keeps all ports on loopback. For public SMTP, explicitly set `0.0.0.0:25`. Leave `RELAY_HOST` blank for local delivery. To enable outbound mail, set the hostname, user and password supplied by your relay. Use port 587 for required STARTTLS or 465 for implicit TLS.

Install the certificate chain and unencrypted PEM key. Replace the sample paths with your own. Repeat after renewal and restart the service.

```bash
sudo install -m 600 /etc/letsencrypt/live/mail.example.org/fullchain.pem /etc/postbox/fullchain.pem
sudo install -m 600 /etc/letsencrypt/live/mail.example.org/privkey.pem /etc/postbox/key.pem
sudo env CREDENTIALS_DIRECTORY=/etc/postbox /usr/local/bin/postbox check
sudo systemd-analyze verify /etc/systemd/system/postbox.service
sudo systemctl enable --now postbox
sudo systemctl status postbox
sudo systemctl show postbox -p MemoryCurrent -p MemoryMax
```

For a local test certificate, run the following before starting the service. It is self-signed and intended only for localhost.

```bash
sudo openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 30 -subj /CN=localhost -addext "subjectAltName=DNS:localhost,IP:127.0.0.1" -out /etc/postbox/fullchain.pem -keyout /etc/postbox/key.pem
sudo chmod 600 /etc/postbox/key.pem
```

## Sign in

Open [webmail](http://127.0.0.1:8787/) and use the mailbox password or run `sudo /usr/local/sbin/fly-mail-login` for a single-use key valid for 60 seconds. In PowerShell, replace the distribution name if needed.

```powershell
wsl -d Ubuntu-24.04-Postbox -u root -- /usr/local/sbin/fly-mail-login | Set-Clipboard
```

This replaces the clipboard contents. Paste the key into the sign-in form. Web sessions default to eight hours. Keep the HTTP listener local.

## Manage the service

Use `sudo systemctl restart postbox` after configuration changes. Inspect logs with `sudo journalctl -u postbox -n 30`. Stop the service before backing up `/var/lib/postbox/mail` and `/etc/postbox`. The mailbox records its owner. Changing the address does not transfer ownership.

For internet mail, point the domain MX at the mail hostname, set its A record and allow TCP 25. Configure SPF, DKIM and DMARC with the relay provider. Only the configured mailbox and its tags receive mail. For remote clients, bind POP and SUBMIT to a private interface and restrict access. See the [README](README.md) for limitations.
