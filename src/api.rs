use super::Result;
use serde_json::Value;
use subtle::ConstantTimeEq;

#[derive(Clone, Copy, Default)]
pub struct Permissions {
    pub read: bool,
    pub flag: bool,
    pub send: bool,
    pub events: bool,
}

struct Token {
    value: String,
    permissions: Permissions,
}
pub struct Access {
    tokens: Vec<Token>,
}

fn permissions(value: &str) -> Result<Permissions> {
    let mut out = Permissions::default();
    for permission in value.split(',').map(str::trim) {
        match permission {
            "" | "read" => out.read = true,
            "flag" => out.flag = true,
            "send" => out.send = true,
            "events" => out.events = true,
            _ => return Err("API permissions accept read,flag,send,events".into()),
        }
    }
    Ok(out)
}

fn valid_token(token: &str, password: &str) -> bool {
    token.len() == 64 && token.bytes().all(|c| c.is_ascii_hexdigit()) && token != password
}

impl Access {
    /// API_TOKENS uses `64-hex:read,flag;64-hex:read,send` entries.
    pub fn parse(token: &str, perms: &str, password: &str, extra: &str) -> Result<Option<Self>> {
        let mut tokens = Vec::new();
        if !token.is_empty() {
            if !valid_token(token, password) {
                return Err(
                    "API_TOKEN must be 64 hex characters and different from the mailbox password"
                        .into(),
                );
            }
            tokens.push(Token {
                value: token.into(),
                permissions: permissions(perms)?,
            });
        }
        for entry in extra.split(';').filter(|e| !e.trim().is_empty()) {
            let (value, perms) = entry
                .trim()
                .split_once(':')
                .ok_or("API_TOKENS entries use TOKEN:permissions")?;
            if !valid_token(value, password) {
                return Err("Each API token must contain 64 hex characters and differ from the mailbox password".into());
            }
            if tokens
                .iter()
                .any(|t: &Token| bool::from(t.value.as_bytes().ct_eq(value.as_bytes())))
            {
                return Err("Duplicate API token".into());
            }
            tokens.push(Token {
                value: value.into(),
                permissions: permissions(perms)?,
            });
        }
        if tokens.is_empty() {
            Ok(None)
        } else {
            Ok(Some(Self { tokens }))
        }
    }

    pub fn authorize(&self, header: &str) -> Option<Permissions> {
        let bearer = header.strip_prefix("Bearer ")?;
        self.tokens
            .iter()
            .find(|t| bool::from(t.value.as_bytes().ct_eq(bearer.as_bytes())))
            .map(|t| t.permissions)
    }

    pub fn validate(
        &self,
        permissions: Permissions,
        op: &str,
        v: &Value,
    ) -> std::result::Result<(), (&'static str, &'static str)> {
        let invalid = ("400 Bad Request", "Invalid operation or parameters");
        match op {
            "status" | "health" => return Ok(()),
            "list" => {
                if !permissions.read {
                    return Err(("403 Forbidden", "Read permission is disabled"));
                }
                if v.get("folder").is_some_and(|f| {
                    !matches!(
                        f.as_str(),
                        Some("inbox" | "star" | "unread" | "archive" | "trash" | "sent")
                    )
                }) || v
                    .get("page")
                    .is_some_and(|p| p.as_u64().is_none_or(|n| n > 249))
                    || v.get("q")
                        .is_some_and(|q| q.as_str().is_none_or(|s| s.len() > 512))
                {
                    return Err(invalid);
                }
                return Ok(());
            }
            "events" if !permissions.events => {
                return Err(("403 Forbidden", "Events permission is disabled"));
            }
            "events" => return Ok(()),
            "bulk_flag" if !permissions.flag => {
                return Err(("403 Forbidden", "Flag changes are disabled"));
            }
            "bulk_flag" => {
                if !matches!(
                    v["flag"].as_str(),
                    Some("read" | "star" | "archive" | "trash")
                ) || !v["on"].is_boolean()
                    || v["ids"].as_array().is_none_or(|ids| {
                        ids.is_empty()
                            || ids.len() > 40
                            || ids
                                .iter()
                                .any(|id| id.as_str().is_none_or(|id| !super::inbox::valid_id(id)))
                    })
                {
                    return Err(invalid);
                }
                return Ok(());
            }
            "send" if !permissions.send => return Err(("403 Forbidden", "Sending is disabled")),
            "send" => {
                return if v["to"].is_string()
                    && v["body"].is_string()
                    && v.get("subject").is_none_or(Value::is_string)
                    && v.get("attachments").is_none_or(|attachments| {
                        attachments.as_array().is_some_and(|items| {
                            items.len() <= 10
                                && items.iter().all(|item| {
                                    item["name"].is_string()
                                        && item["data"].is_string()
                                        && item.get("type").is_none_or(Value::is_string)
                                })
                        })
                    })
                    && v.get("reply_to_id")
                        .is_none_or(|id| id.as_str().is_some_and(super::inbox::valid_id))
                {
                    Ok(())
                } else {
                    Err(invalid)
                };
            }
            "flag" if !permissions.flag => {
                return Err(("403 Forbidden", "Flag changes are disabled"));
            }
            "flag"
                if !v["on"].is_boolean()
                    || !matches!(
                        v["flag"].as_str(),
                        Some("read" | "star" | "archive" | "trash")
                    ) =>
            {
                return Err(invalid);
            }
            "read" | "download" | "attachment" | "flag" if !permissions.read => {
                return Err(("403 Forbidden", "Read permission is disabled"));
            }
            "read" | "download" | "flag" => {}
            "attachment" => {
                if v.get("part")
                    .is_none_or(|p| p.as_u64().is_none_or(|n| n > 19))
                {
                    return Err(invalid);
                }
                let id = v["id"].as_str().ok_or(invalid)?;
                if !super::inbox::valid_id(id) {
                    return Err(invalid);
                }
                return Ok(());
            }
            _ => return Err(invalid),
        }
        let id = v["id"].as_str().ok_or(invalid)?;
        if !super::inbox::valid_id(id) {
            return Err(invalid);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn per_token_permissions_are_enforced() {
        let read = "d".repeat(64);
        let send = "e".repeat(64);
        let access = Access::parse(&read, "read", "", &format!("{send}:send"))
            .unwrap()
            .unwrap();
        let r = access.authorize(&format!("Bearer {read}")).unwrap();
        assert!(r.read && !r.send);
        assert!(
            access
                .validate(r, "list", &json!({"folder":"sent"}))
                .is_ok()
        );
        assert!(access.validate(r, "send", &json!({})).is_err());
        let s = access.authorize(&format!("Bearer {send}")).unwrap();
        assert!(s.send && !s.read);
        assert!(access.validate(s, "list", &json!({})).is_err());
        assert!(access.validate(s, "send", &json!({})).is_err());
    }
    #[test]
    fn rejects_weak_duplicate_or_unknown_credentials() {
        let key = "d".repeat(64);
        assert!(Access::parse(&key, "all", "", "").is_err());
        assert!(Access::parse(&key, "read", "", &format!("{key}:send")).is_err());
        assert!(Access::parse("", "", "", "token:read").is_err());
        assert!(Access::parse(&key, "read", &key, "").is_err());
    }
}
