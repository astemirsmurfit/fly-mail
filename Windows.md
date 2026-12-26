**English** · [Русский](Windows.ru.md)

# FlyMail on Windows x64

For Ubuntu running under WSL, use the [Ubuntu guide](Ubuntu.md). For native Windows, install stable Rust and MSVC build tools. Open PowerShell in a fresh checkout.

```powershell
cargo build --release --locked
Copy-Item .\target\release\postbox.exe .
Copy-Item postbox.conf.example postbox.conf
.\postbox.exe password
notepad.exe postbox.conf
```

Set `ADDRESS` to the mailbox address and `PASSWORD` to the generated value. Keep the directory private. Place the certificate chain in `fullchain.pem` and an unencrypted PEM private key in `key.pem`. Leave the relay host blank for local delivery or configure the provider's hostname, user, password and TLS port (587 for STARTTLS, 465 for implicit TLS).

Run `.\postbox.exe` from this directory. Open [webmail](http://127.0.0.1:8787/) and enter the mailbox password. For desktop clients, use the full address, POP3 on 995 and SMTP on 465, both with SSL/TLS. Use a hostname covered by your certificate.

Stop with Ctrl+C before backing up the mail directory and configuration. The Windows Job Object caps process commit. The OS, disk cache and compiler have separate memory requirements. See [operating limits](README.md#operating-limits) before enabling public mail.
