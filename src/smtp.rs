use super::*;
fn path<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if !s.get(..prefix.len())?.eq_ignore_ascii_case(prefix) {
        return None;
    }
    let (v, rest) = s[prefix.len()..]
        .trim_start()
        .strip_prefix('<')?
        .split_once('>')?;
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    Some(v)
}
fn plain_fields(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut fields = data.split(|b| *b == 0);
    let (identity, user, password) = (fields.next()?, fields.next()?, fields.next()?);
    if fields.next().is_some()
        || user.is_empty()
        || password.is_empty()
        || (!identity.is_empty() && !identity.eq_ignore_ascii_case(user))
    {
        return None;
    }
    Some((user, password))
}
#[test]
fn plain_requires_matching_identity() {
    assert!(plain_fields(b"\0a\0pass").is_some());
    assert!(plain_fields(b"A\0a\0pass").is_some());
    for invalid in [
        b"b\0a\0pass".as_slice(),
        b"a\0pass",
        b"\0a\0pass\0",
        b"\0a\0",
    ] {
        assert!(plain_fields(invalid).is_none())
    }
}
pub(super) fn smtp(a: &App, mut c: Channel, mut raw: Option<Timed>) -> Result {
    let max = a.limits.message_bytes;
    let submission = raw.is_none();
    let mut auth = !submission;
    let mut hello = false;
    let mut sender = false;
    let mut recipient = None;
    let start = Instant::now();
    say(&mut c, "220 FlyMail ESMTP")?;
    for _ in 0..200 {
        if start.elapsed().as_secs() > 600 {
            break;
        }
        let (op, arg) = command(&mut c)?;
        let response = match op.as_str() {
            "EHLO" | "HELO" => {
                hello = true;
                sender = false;
                recipient = None;
                let extra = if submission {
                    "250-AUTH PLAIN\r\n"
                } else if raw.is_some() {
                    "250-STARTTLS\r\n"
                } else {
                    ""
                };
                if op == "HELO" {
                    "250 FlyMail"
                } else {
                    say(
                        &mut c,
                        &format!("250-FlyMail\r\n{extra}250-8BITMIME\r\n250 SIZE {max}"),
                    )?;
                    continue;
                }
            }
            "STARTTLS" if raw.is_some() && hello && !sender => {
                if !c.buffer().is_empty() {
                    return Ok(());
                }
                say(&mut c, "220 Begin TLS")?;
                c = a.secure(raw.take().unwrap())?;
                hello = false;
                continue;
            }
            "AUTH" if hello && !auth => {
                let mut parts = arg.split_whitespace();
                if !parts.next().unwrap_or("").eq_ignore_ascii_case("PLAIN") {
                    say(&mut c, "504 Use PLAIN")?;
                    continue;
                }
                let token = if let Some(v) = parts.next() {
                    v.to_string()
                } else {
                    say(&mut c, "334 ")?;
                    String::from_utf8(line(&mut c)?)?
                };
                let data = STANDARD.decode(token.trim()).unwrap_or_default();
                if parts.next().is_some()
                    || !plain_fields(&data).is_some_and(|(user, pass)| a.auth(user, pass))
                {
                    say(&mut c, "535 Authentication failed")?;
                    return Ok(());
                }
                auth = true;
                "235 Authenticated"
            }
            "MAIL" if !auth => "530 Authentication required",
            "MAIL" if hello && !sender => {
                let Some(from) = path(&arg, "FROM:") else {
                    say(&mut c, "501 Bad sender")?;
                    continue;
                };
                if submission && !from.eq_ignore_ascii_case(&a.addr) {
                    "553 Sender denied"
                } else if arg.split_whitespace().any(|v| {
                    v.to_ascii_uppercase()
                        .strip_prefix("SIZE=")
                        .and_then(|n| n.parse::<usize>().ok())
                        .is_some_and(|n| n > max)
                }) {
                    "552 Too large"
                } else {
                    sender = true;
                    "250 OK"
                }
            }
            "RCPT" if sender => {
                let Some(to) = path(&arg, "TO:") else {
                    say(&mut c, "501 Bad recipient")?;
                    continue;
                };
                if recipient.is_some() {
                    "452 One recipient per transaction"
                } else if !is_local(&a.addr, to) && (!submission || a.relay.is_none()) {
                    "550 Relay denied"
                } else if let Ok(addr) = to.parse::<lettre::Address>() {
                    recipient = Some(addr);
                    "250 OK"
                } else {
                    "550 Invalid recipient"
                }
            }
            "DATA" if recipient.is_some() && arg.is_empty() => {
                let to = recipient.take().unwrap();
                sender = false;
                let local = is_local(&a.addr, to.as_ref());
                let mut pending = if local {
                    match inbox::Pending::new() {
                        Ok(f) => Some(f),
                        Err(_) => {
                            say(&mut c, "452 Storage unavailable")?;
                            continue;
                        }
                    }
                } else {
                    None
                };
                let mut size = 0;
                say(&mut c, "354 End with CRLF dot CRLF")?;
                let mut body = Vec::new();
                let mut v = Vec::with_capacity(2049);
                loop {
                    read_line_into(&mut c, &mut v)?;
                    if v == b".\r\n" {
                        break;
                    }
                    let chunk = v.strip_prefix(b".").unwrap_or(&v);
                    if size + chunk.len() > max || start.elapsed().as_secs() > 600 {
                        say(&mut c, "552 Size or time limit")?;
                        return Ok(());
                    }
                    size += chunk.len();
                    if let Some(f) = pending.as_mut() {
                        if f.append(chunk).is_err() {
                            say(&mut c, "452 Storage unavailable")?;
                            return Ok(());
                        }
                    } else {
                        body.extend_from_slice(chunk)
                    }
                }
                if size == 0 {
                    "554 Empty message"
                } else if let Some(f) = pending {
                    match f.commit(a, size as u64) {
                        Ok(()) => "250 Stored",
                        Err(_) => "452 Storage unavailable",
                    }
                } else {
                    let env = Envelope::new(Some(a.addr.parse()?), vec![to])?;
                    match a.relay.as_ref().unwrap().send_raw(&env, &body) {
                        Ok(_) => "250 Relayed",
                        Err(e) if e.is_permanent() => "554 Relay rejected message",
                        Err(_) => "451 Relay unavailable",
                    }
                }
            }
            "NOOP" => "250 OK",
            "RSET" => {
                sender = false;
                recipient = None;
                "250 Reset"
            }
            "QUIT" => {
                say(&mut c, "221 Bye")?;
                return Ok(());
            }
            _ => "503 Invalid command or sequence",
        };
        say(&mut c, response)?
    }
    say(&mut c, "421 Session limit")?;
    Ok(())
}
