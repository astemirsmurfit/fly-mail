#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
if [[ $EUID != 0 || $(uname -m) != x86_64 ]]; then
 echo "Run sudo bash install.sh on Ubuntu Server x86_64" >&2
 exit 1
fi
umask 077
for f in /usr/local/bin/postbox /usr/local/sbin/fly-mail-login /etc/systemd/system/postbox.service /etc/postbox/postbox.conf /var/lib/postbox; do
 if [[ -e "$f" || -L "$f" ]]; then echo "Already exists: $f. See README.md" >&2; exit 1;fi
done
install -d -m 0700 /etc/postbox
install -m 0755 postbox /usr/local/bin/postbox
install -m 0700 fly-mail-login /usr/local/sbin/fly-mail-login
install -m 0644 postbox.service /etc/systemd/system/postbox.service
pw=$(openssl rand -hex 32)
while IFS= read -r setting; do
 if [[ $setting == PASSWORD= ]]; then printf 'PASSWORD=%s\n' "$pw"
 else printf '%s\n' "$setting"; fi
done < postbox.conf.example > /etc/postbox/postbox.conf
unset pw
systemctl daemon-reload
echo 'Edit /etc/postbox/postbox.conf and install fullchain.pem and key.pem in /etc/postbox before starting the service.'
