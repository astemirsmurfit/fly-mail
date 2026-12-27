use super::*;
use inbox::{StoreError, flags};
use lettre::message::{Attachment, MultiPart, SinglePart, header::ContentType};
use mail_parser::MessageParser;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::Path;
const PAGE: usize = 40;
const READ: u8 = 1;
const STAR: u8 = 2;
const ARCHIVE: u8 = 4;
const TRASH: u8 = 8;
const SENT: u8 = 16;
struct Web {
    app: Arc<App>,
    port: u16,
    loopback: bool,
    sessions: Mutex<Vec<Session>>,
    login_attempts: Mutex<HashMap<IpAddr, Vec<Instant>>>,
    events: Mutex<Vec<Value>>,
    changes: Mutex<()>,
}
struct Session {
    key: String,
    created: Instant,
    touched: Instant,
    ip: IpAddr,
}
pub fn start(app: Arc<App>, bind: &str, port: u16) -> Result {
    let ip: std::net::IpAddr = if bind.is_empty() {
        "127.0.0.1".parse()?
    } else {
        bind.parse()?
    };
    let l = TcpListener::bind((ip, port))?;
    let actual_port = l.local_addr()?.port();
    let display_ip = if ip.is_unspecified() {
        "127.0.0.1".parse()?
    } else {
        ip
    };
    println!(
        "FlyMail http://{}",
        std::net::SocketAddr::new(display_ip, actual_port)
    );
    let events = fs::read_to_string("web-events.jsonl")
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect::<Vec<_>>();
    let w = Arc::new(Web {
        app,
        port: actual_port,
        loopback: ip.is_loopback(),
        sessions: Mutex::new(vec![]),
        login_attempts: Mutex::new(HashMap::new()),
        events: Mutex::new(
            events
                .into_iter()
                .rev()
                .take(100)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect(),
        ),
        changes: Mutex::new(()),
    });
    for _ in 0..3 {
        let w = w.clone();
        let l = l.try_clone()?;
        std::thread::Builder::new()
            .stack_size(3 * 1024 * 1024)
            .spawn(move || {
                loop {
                    let Ok((mut s, peer)) = l.accept() else {
                        std::thread::sleep(Duration::from_millis(300));
                        continue;
                    };
                    let timeout = Some(Duration::from_secs(8));
                    if s.set_read_timeout(timeout).is_ok() && s.set_write_timeout(timeout).is_ok() {
                        let _ = w.handle(&mut s, peer.ip());
                    }
                }
            })?;
    }
    Ok(())
}
fn respond(s: &mut TcpStream, status: &str, mime: &str, data: &[u8]) -> Result {
    write!(
        s,
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\nCross-Origin-Resource-Policy: same-origin\r\nPermissions-Policy: camera=(), microphone=(), geolocation=()\r\nContent-Security-Policy: default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; object-src 'none'; form-action 'none'\r\n\r\n",
        data.len()
    )?;
    s.write_all(data)?;
    Ok(())
}
fn failure(error: &(dyn std::error::Error + 'static)) -> (&'static str, Value) {
    let (status, code, message) = match error.downcast_ref::<StoreError>() {
        Some(StoreError::Full) => (
            "409 Conflict",
            "mailbox_full",
            "Mailbox full. Permanently delete messages or increase the quota before retrying.",
        ),
        Some(StoreError::Missing) => ("404 Not Found", "message_not_found", "Message not found"),
        Some(StoreError::InvalidId) => ("400 Bad Request", "invalid_id", "Invalid message ID"),
        Some(StoreError::Unconfirmed) => (
            "503 Service Unavailable",
            "delivery_unknown",
            "Could not confirm delivery. Check the mailbox before retrying.",
        ),
        None if error.is::<io::Error>() => (
            "503 Service Unavailable",
            "storage_error",
            "Mailbox storage unavailable. Check the mailbox and disk.",
        ),
        None => (
            "500 Internal Server Error",
            "operation_failed",
            "Could not complete the operation.",
        ),
    };
    (
        status,
        json!({"error":message,"code":code,"retryable":false}),
    )
}

fn preview(path: &Path) -> io::Result<(Vec<u8>, bool)> {
    let file = File::open(path)?;
    let truncated = file.metadata()?.len() > limits::MIB as u64;
    let mut bytes = Vec::new();
    file.take(limits::MIB as u64).read_to_end(&mut bytes)?;
    Ok((bytes, truncated))
}

fn reply_headers(
    builder: lettre::message::MessageBuilder,
    path: &Path,
) -> Result<lettre::message::MessageBuilder> {
    let (bytes, _) = preview(path)?;
    let Some(m) = MessageParser::default().parse_headers(&bytes) else {
        return Ok(builder);
    };
    let valid = |id: &&str| {
        id.len() <= 254
            && id.contains('@')
            && id
                .bytes()
                .all(|c| c.is_ascii_graphic() && !matches!(c, b'<' | b'>'))
    };
    let Some(parent) = m.message_id().filter(valid) else {
        return Ok(builder);
    };
    let mut references: Vec<_> = m
        .references()
        .or_else(|| m.in_reply_to())
        .into_iter()
        .flat_map(|v| v.iter())
        .rev()
        .filter(valid)
        .take(20)
        .map(|s| format!("<{s}>"))
        .collect();
    references.reverse();
    let id = format!("<{parent}>");
    references.push(id.clone());
    Ok(builder.in_reply_to(id).references(references.join(" ")))
}

fn headers(raw: &[u8]) -> (String, String, String) {
    let Some(m) = MessageParser::default().parse_headers(raw) else {
        return Default::default();
    };
    let from = m.from().and_then(|a| a.first());
    (
        m.subject().unwrap_or("").chars().take(240).collect(),
        from.as_ref()
            .and_then(|f| f.name())
            .unwrap_or("")
            .chars()
            .take(100)
            .collect(),
        from.and_then(|f| f.address())
            .unwrap_or("")
            .chars()
            .take(254)
            .collect(),
    )
}
fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn json_response(s: &mut TcpStream, status: &str, mut value: Value) -> Result {
    if value.get("error").is_some() && value.get("code").is_none() {
        value["code"] = json!(match status {
            "401 Unauthorized" => "unauthorized",
            "403 Forbidden" => "forbidden",
            "429 Too Many Requests" => "rate_limited",
            "404 Not Found" => "api_disabled",
            "411 Length Required" => "length_required",
            "413 Payload Too Large" => "payload_too_large",
            "415 Unsupported Media Type" => "unsupported_media_type",
            "422 Unprocessable Entity" => "invalid_message",
            _ => "invalid_request",
        });
        value["retryable"] = json!(false);
    }
    respond(s, status, "application/json", &serde_json::to_vec(&value)?)
}
// Only fixed-length, one-request-per-connection HTTP is supported.
fn allowed_headers(headers: &[httparse::Header<'_>]) -> bool {
    let singles = [
        "host",
        "origin",
        "authorization",
        "x-session",
        "content-type",
        "content-length",
    ];
    !headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case("transfer-encoding"))
        && singles.into_iter().all(|name| {
            headers
                .iter()
                .filter(|h| h.name.eq_ignore_ascii_case(name))
                .count()
                <= 1
        })
}
impl Web {
    fn api_v1(&self, s: &mut TcpStream, v: &Value, permissions: api::Permissions) -> Result {
        let Some(access) = &self.app.api else {
            return json_response(s, "404 Not Found", json!({"error":"API disabled"}));
        };
        let op = field(v, "op");
        if let Err((status, message)) = access.validate(permissions, op, v) {
            return json_response(s, status, json!({"error":message}));
        }
        if op == "status" || op == "health" {
            let l = self.app.limits;
            let (messages, bytes) = *self.app.delivery.lock().unwrap();
            let (queued, queued_bytes) = outbox::stats();
            return json_response(
                s,
                "200 OK",
                json!({"version":1,"address":self.app.addr,"relay":self.app.relay.is_some(),"messages":messages,"bytes":bytes,
 "queued":queued,"queued_bytes":queued_bytes,
 "permissions":{"read":permissions.read,"flag":permissions.flag,"send":permissions.send,"events":permissions.events},
 "limits":{"memory_mib":l.memory_mib,"message_bytes":l.message_bytes,"mailbox_bytes":l.mailbox_bytes,"messages":l.messages}}),
            );
        }
        if op == "events" {
            return json_response(
                s,
                "200 OK",
                json!({"items":self.events.lock().unwrap().clone()}),
            );
        }
        match self.action(op, v) {
            Ok(value) if value.get("error").is_some() => {
                json_response(s, "422 Unprocessable Entity", value)
            }
            Ok(value) => json_response(s, "200 OK", value),
            Err(e) => {
                let (status, body) = failure(e.as_ref());
                json_response(s, status, body)
            }
        }
    }

    fn handle(&self, s: &mut TcpStream, peer: IpAddr) -> Result {
        let mut buf = [0; 8192];
        let mut len = 0;
        let mut h = [httparse::EMPTY_HEADER; 48];
        let mut req = httparse::Request::new(&mut h);
        let start = Instant::now();
        let offset = loop {
            let previous = len;
            let n = s.read(&mut buf[len..])?;
            if n == 0 || start.elapsed().as_secs() > 12 {
                return Ok(());
            }
            len += n;
            if buf[previous.saturating_sub(3)..len]
                .windows(4)
                .any(|p| p == b"\r\n\r\n")
            {
                if let httparse::Status::Complete(n) = req.parse(&buf[..len])? {
                    break n;
                } else {
                    return Ok(());
                }
            }
        };
        let header = |name: &str| {
            req.headers
                .iter()
                .find(|h| h.name.eq_ignore_ascii_case(name))
                .and_then(|h| std::str::from_utf8(h.value).ok())
                .unwrap_or("")
        };
        let request_host = header("host");
        let valid_host = request_host.ends_with(&format!(":{}", self.port))
            && request_host.bytes().all(|b| b.is_ascii_graphic())
            && (!self.loopback || {
                let hostname = request_host
                    .rsplit_once(':')
                    .map(|(host, _)| host.trim_matches(['[', ']']))
                    .unwrap_or("");
                hostname.eq_ignore_ascii_case("localhost")
                    || hostname
                        .parse::<std::net::IpAddr>()
                        .is_ok_and(|ip| ip.is_loopback())
            });
        if !allowed_headers(req.headers) || !valid_host {
            return json_response(
                s,
                "400 Bad Request",
                json!({"error":"Invalid request headers"}),
            );
        }
        let path = req.path.unwrap_or("");
        match (req.method, path) {
            (Some("GET"), "/") => {
                return respond(
                    s,
                    "200 OK",
                    "text/html; charset=utf-8",
                    include_bytes!("index.html"),
                );
            }
            (Some("GET"), "/app.js") => {
                return respond(
                    s,
                    "200 OK",
                    "text/javascript; charset=utf-8",
                    include_bytes!("app.js"),
                );
            }
            (Some("POST"), "/api/v1") => {}
            (Some("POST"), "/api")
                if header("origin") == format!("http://{request_host}")
                    && header("content-type") == "application/json" => {}
            _ => return respond(s, "404 Not Found", "text/plain", b"Not found"),
        }
        let Ok(size) = header("content-length").parse::<usize>() else {
            return json_response(
                s,
                "411 Length Required",
                json!({"error":"Expected Content-Length"}),
            );
        };
        const MAX_BODY: usize = 8 * 1024 * 1024;
        if size > MAX_BODY || len - offset > size {
            return json_response(
                s,
                "413 Payload Too Large",
                json!({"error":"Body exceeds 8 MiB"}),
            );
        }
        let mut body = vec![0; size];
        body[..len - offset].copy_from_slice(&buf[offset..len]);
        Timed(s.try_clone()?, start + Duration::from_secs(16))
            .read_exact(&mut body[len - offset..])?;
        if path == "/api/v1" {
            let Some(access) = &self.app.api else {
                return json_response(s, "404 Not Found", json!({"error":"API disabled"}));
            };
            if req
                .headers
                .iter()
                .any(|h| h.name.eq_ignore_ascii_case("origin"))
            {
                return json_response(
                    s,
                    "403 Forbidden",
                    json!({"error":"Browser origins are not accepted"}),
                );
            }
            let Some(_permissions) = access.authorize(header("authorization")) else {
                return json_response(
                    s,
                    "401 Unauthorized",
                    json!({"error":"Invalid bearer token"}),
                );
            };
            if header("content-type").split(';').next() != Some("application/json") {
                return json_response(
                    s,
                    "415 Unsupported Media Type",
                    json!({"error":"Expected application/json"}),
                );
            }
        }
        let Ok(v) = serde_json::from_slice::<Value>(&body) else {
            return json_response(s, "400 Bad Request", json!({"error":"Invalid JSON"}));
        };
        if path == "/api/v1" {
            let permissions = self
                .app
                .api
                .as_ref()
                .unwrap()
                .authorize(header("authorization"))
                .unwrap();
            return self.api_v1(s, &v, permissions);
        }
        let op = field(&v, "op");
        let token = header("x-session");
        let mut sessions = self.sessions.lock().unwrap();
        sessions.retain(|session| {
            session.touched.elapsed().as_secs() < self.app.limits.session_hours as u64 * 3600
        });
        let result = if op == "login" {
            let password = if field(&v, "password").is_empty() {
                field(&v, "code")
            } else {
                field(&v, "password")
            };
            let totp = field(&v, "totp");
            let allowed = {
                let mut attempts = self.login_attempts.lock().unwrap();
                let values = attempts.entry(peer).or_default();
                values.retain(|time| time.elapsed() < Duration::from_secs(600));
                values.len() < 8
            };
            if !allowed {
                drop(sessions);
                self.record_event("login_rate_limited", peer);
                return json_response(
                    s,
                    "429 Too Many Requests",
                    json!({"error":"Too many sign-in attempts. Try again in ten minutes."}),
                );
            }
            let file = Path::new("web.once");
            let once = password.len() == 64
                && file
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|t| t.as_secs() < 60)
                && fs::read_to_string(file)
                    .is_ok_and(|val| bool::from(val.trim().as_bytes().ct_eq(password.as_bytes())))
                && fs::remove_file(file).is_ok();
            let password_ok = once || self.app.secret.verify(password.as_bytes());
            let totp_ok = self.app.totp_secret.as_ref().is_none_or(|secret| {
                auth::verify_totp(
                    secret,
                    totp.as_bytes(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs(),
                )
            });
            if !password_ok || !totp_ok {
                self.login_attempts
                    .lock()
                    .unwrap()
                    .entry(peer)
                    .or_default()
                    .push(Instant::now());
                self.record_event("login_failed", peer);
                drop(sessions);
                std::thread::sleep(Duration::from_millis(450));
                return json_response(
                    s,
                    "401 Unauthorized",
                    json!({"error":"Invalid password or verification code"}),
                );
            }
            let key = format!(
                "{:032x}{:032x}",
                rand::random::<u128>(),
                rand::random::<u128>()
            );
            if sessions.len() >= 12 {
                sessions.remove(0);
            }
            sessions.push(Session {
                key: key.clone(),
                created: Instant::now(),
                touched: Instant::now(),
                ip: peer,
            });
            self.login_attempts.lock().unwrap().remove(&peer);
            self.record_event("login_success", peer);
            drop(sessions);
            json!({"key":key})
        } else if !sessions
            .iter()
            .any(|session| bool::from(session.key.as_bytes().ct_eq(token.as_bytes())))
        {
            drop(sessions);
            return json_response(s, "401 Unauthorized", json!({"error":"Session expired"}));
        } else if op == "sessions" {
            json!({"items":sessions.iter().map(|session| json!({"current":bool::from(session.key.as_bytes().ct_eq(token.as_bytes())),"ip":session.ip.to_string(),"seconds_active":session.created.elapsed().as_secs(),"seconds_idle":session.touched.elapsed().as_secs()})).collect::<Vec<_>>()})
        } else if op == "revoke_all" {
            sessions.clear();
            drop(sessions);
            self.record_event("sessions_revoked", peer);
            json!({"ok":true})
        } else if op == "logout" {
            sessions.retain(|session| !bool::from(session.key.as_bytes().ct_eq(token.as_bytes())));
            drop(sessions);
            self.record_event("logout", peer);
            json!({})
        } else {
            if let Some(session) = sessions
                .iter_mut()
                .find(|session| bool::from(session.key.as_bytes().ct_eq(token.as_bytes())))
            {
                session.touched = Instant::now();
            }
            drop(sessions);
            match self.action(op, &v) {
                Ok(val) => val,
                Err(e) => failure(e.as_ref()).1,
            }
        };
        respond(
            s,
            "200 OK",
            "application/json",
            &serde_json::to_vec(&result)?,
        )
    }
    fn record_event(&self, event: &str, peer: IpAddr) {
        let entry = json!({"time":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs(),"event":event,"ip":peer.to_string()});
        let path = Path::new("web-events.jsonl");
        if path
            .metadata()
            .is_ok_and(|metadata| metadata.len() > 8 * limits::MIB as u64)
        {
            let _ = fs::remove_file(path);
        }
        if let Ok(mut file) = File::options().create(true).append(true).open(path) {
            let _ = writeln!(file, "{entry}");
        }
        let mut events = self.events.lock().unwrap();
        if events.len() >= 100 {
            events.remove(0);
        }
        events.push(entry);
    }
    fn action(&self, op: &str, v: &Value) -> Result<Value> {
        let a = &self.app;
        if op == "list" {
            let folder = field(v, "folder");
            let query = field(v, "q").to_lowercase();
            let offset = v["page"].as_u64().unwrap_or(0).min(250) as usize * PAGE;
            let mut items = vec![];
            let mut total = 0;
            let mut unread = 0;
            let files = inbox::list()?;
            let size = files.iter().map(|m| m.size).sum::<u64>();
            for m in files.iter().rev() {
                let f = flags(&m.path)?;
                if f & (TRASH | ARCHIVE | SENT | READ) == 0 {
                    unread += 1
                }
                if !(match folder {
                    "star" => f & STAR != 0 && f & TRASH == 0,
                    "archive" => f & ARCHIVE != 0 && f & (TRASH | SENT) == 0,
                    "trash" => f & TRASH != 0,
                    "sent" => f & SENT != 0 && f & TRASH == 0,
                    "unread" => f & (READ | ARCHIVE | TRASH | SENT) == 0,
                    _ => f & (ARCHIVE | TRASH) == 0,
                }) {
                    continue;
                }
                if query.is_empty() && (total < offset || items.len() == PAGE) {
                    total += 1;
                    continue;
                }
                let mut bytes = Vec::new();
                let file = match File::open(&m.path) {
                    Ok(file) => file,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(e.into()),
                };
                file.take(16384).read_to_end(&mut bytes)?;
                let (subject, name, from) = headers(&bytes);
                if !query.is_empty() {
                    let header_match = format!("{subject} {name} {from}")
                        .to_lowercase()
                        .contains(&query);
                    if !header_match {
                        let (sample, _) = preview(&m.path)?;
                        let body_match =
                            MessageParser::default()
                                .parse(&sample)
                                .is_some_and(|message| {
                                    message
                                        .body_text(0)
                                        .is_some_and(|body| body.to_lowercase().contains(&query))
                                });
                        if !body_match {
                            continue;
                        }
                    }
                }
                total += 1;
                if total <= offset || items.len() == PAGE {
                    continue;
                }
                let route = smtp::envelope(&bytes);
                items.push(json!({"id":m.id,"received_at":m.received_us/1000,
                    "envelope_to":route.map(|r|r.1),"envelope_from":route.map(|r|r.0),"subject":subject,"name":name,"from":from,"flags":f,"size":m.size}))
            }
            return Ok(
                json!({"items":items,"total":total,"unread":unread,"size":size,"quota":a.limits.mailbox_bytes,"addr":a.addr,"relay":a.relay.is_some()}),
            );
        }
        if op == "send" {
            return self.send(v);
        }
        if op == "bulk_flag" {
            let mask = match field(v, "flag") {
                "read" => READ,
                "star" => STAR,
                "archive" => ARCHIVE,
                "trash" => TRASH,
                _ => return Err("invalid flag".into()),
            };
            let _g = self.changes.lock().unwrap();
            let _store = a.delivery.lock().unwrap();
            let mut changed = 0;
            for id in v["ids"].as_array().unwrap() {
                let path = inbox::resolve(a, id.as_str().unwrap())?;
                let old = flags(&path)?;
                let new = if v["on"] == true {
                    old | mask
                } else {
                    old & !mask
                };
                inbox::set_flags(&path, new)?;
                changed += 1;
            }
            return Ok(json!({"changed":changed}));
        }
        let path = inbox::resolve(a, field(v, "id"))?;
        if op == "purge" {
            let Ok(_pop) = a.pop.try_lock() else {
                return Ok(json!({"error":"Mailbox busy. Retry after the POP3 session ends."}));
            };
            let _g = self.changes.lock().unwrap();
            let mut usage = a.delivery.lock().unwrap();
            if flags(&path)? & TRASH == 0 {
                return Err("not trashed".into());
            }
            let size = path.metadata()?.len();
            inbox::remove(&path, size, &mut usage)?;
            inbox::sync_directory()?;
            return Ok(json!({"ok":true}));
        }
        if op == "flag" {
            let _g = self.changes.lock().unwrap();
            let _store = a.delivery.lock().unwrap();
            if !path.is_file() {
                return Err(StoreError::Missing.into());
            }
            let mask = match field(v, "flag") {
                "read" => READ,
                "star" => STAR,
                "archive" => ARCHIVE,
                "trash" => TRASH,
                _ => return Err("bad flag".into()),
            };
            let f = flags(&path)?;
            let new = if v["on"] == true { f | mask } else { f & !mask };
            inbox::set_flags(&path, new)?;
            return Ok(json!({"flags":new}));
        }
        if op == "download" {
            return Ok(json!({"eml":STANDARD.encode(fs::read(path)?)}));
        }
        if op == "attachment" {
            let bytes = fs::read(path)?;
            let m = MessageParser::default()
                .parse(&bytes)
                .ok_or("invalid message")?;
            let index = v["part"].as_u64().unwrap_or(usize::MAX as u64) as usize;
            let part = m.attachments().nth(index).ok_or("attachment not found")?;
            let name = part
                .attachment_name()
                .unwrap_or("attachment.bin")
                .chars()
                .filter(|c| !c.is_control())
                .take(180)
                .collect::<String>();
            let content_type = part
                .content_type()
                .map(|t| format!("{}/{}", t.ctype(), t.subtype().unwrap_or("octet-stream")))
                .unwrap_or_else(|| "application/octet-stream".into());
            return Ok(
                json!({"name":name,"content_type":content_type,"data":STANDARD.encode(part.decoded())}),
            );
        }
        if op != "read" {
            return Err("bad action".into());
        }
        let (bytes, truncated) = preview(&path)?;
        let m = MessageParser::default()
            .parse(&bytes)
            .ok_or("invalid message")?;
        let body = m.body_text(0).unwrap_or_default();
        let to = m
            .to()
            .and_then(|a| a.first())
            .and_then(|f| f.address())
            .unwrap_or("");
        let reply_to: Vec<_> = m
            .reply_to()
            .or_else(|| m.from())
            .into_iter()
            .flat_map(|a| a.mailboxes())
            .filter_map(|mailbox| mailbox.address())
            .filter(|s| s.parse::<lettre::Address>().is_ok())
            .take(50)
            .collect();
        let route = smtp::envelope(&bytes);
        Ok(json!({"body":body.chars().take(100000).collect::<String>(),
            "truncated":truncated||body.chars().count()>100000,
            "to":to,"reply_to":reply_to.first(),"reply_options":reply_to,
            "envelope_from":route.map(|r|r.0),"envelope_to":route.map(|r|r.1),
            "attachments":m.attachments().enumerate().map(|(index,p)| json!({"part":index,"name":p.attachment_name().unwrap_or("attachment.bin").chars().take(180).collect::<String>(),"size":p.decoded_len()})).collect::<Vec<_>>(),"attachments_partial":truncated}))
    }

    fn send(&self, v: &Value) -> Result<Value> {
        let a = &self.app;

        let to = field(v, "to");
        let subject = field(v, "subject");
        let text = field(v, "body");
        let has_attachments = v
            .get("attachments")
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty());
        if subject.len() > 600
            || subject.contains(['\r', '\n'])
            || to.contains(['\r', '\n'])
            || (text.trim().is_empty() && !has_attachments)
        {
            return Ok(json!({"error":"Check the subject and message body."}));
        }
        let Ok(dest) = to.parse::<lettre::Address>() else {
            return Ok(json!({"error":"Check the recipient address."}));
        };
        let mut builder = lettre::Message::builder()
            .from(a.addr.parse()?)
            .to(lettre::message::Mailbox::new(None, dest))
            .subject(subject)
            .message_id(Some(format!(
                "<{:032x}@{}>",
                rand::random::<u128>(),
                a.addr.rsplit_once('@').unwrap().1
            )))
            .header(lettre::message::header::ContentType::TEXT_PLAIN);
        if let Some(parent) = v.get("reply_to_id") {
            let path = inbox::resolve(a, parent.as_str().ok_or(StoreError::InvalidId)?)?;
            builder = reply_headers(builder, &path)?;
        }
        let attachments = v
            .get("attachments")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if attachments.len() > 10 {
            return Ok(json!({"error":"Use at most 10 attachments per message."}));
        }
        let mut total_attachment_bytes = 0usize;
        let mut parts = Vec::new();
        for attachment in attachments {
            let name = field(&attachment, "name");
            let mime = field(&attachment, "type");
            let encoded = field(&attachment, "data");
            if name.is_empty()
                || name.len() > 180
                || name.contains(['/', '\\', '\r', '\n'])
                || name.chars().any(char::is_control)
                || encoded.len() > 6 * 1024 * 1024
            {
                return Ok(json!({"error":"Invalid attachment name or size."}));
            }
            let Ok(bytes) = STANDARD.decode(encoded) else {
                return Ok(json!({"error":"Invalid attachment data."}));
            };
            total_attachment_bytes = total_attachment_bytes.saturating_add(bytes.len());
            let content_type = ContentType::parse(if mime.is_empty() {
                "application/octet-stream"
            } else {
                mime
            })
            .unwrap_or(ContentType::parse("application/octet-stream").unwrap());
            parts.push(Attachment::new(name.into()).body(bytes, content_type));
        }
        if total_attachment_bytes > 4 * limits::MIB {
            return Ok(json!({"error":"Attachments exceed 4 MiB."}));
        }
        let message = if parts.is_empty() {
            builder
                .header(ContentType::TEXT_PLAIN)
                .body(text.to_owned())?
        } else {
            let mut multipart = MultiPart::mixed().singlepart(SinglePart::plain(text.to_owned()));
            for part in parts {
                multipart = multipart.singlepart(part);
            }
            builder.multipart(multipart)?
        };
        let mut data = message.formatted();
        if data.len() > a.limits.message_bytes {
            return Ok(json!({"error":"Message exceeds the configured size limit."}));
        }
        if is_local(&a.addr, to) {
            if !data.ends_with(b"\r\n") {
                data.extend_from_slice(b"\r\n")
            }
            if data.split(|b| *b == b'\n').any(|l| l.len() > 2047) {
                return Ok(
                    json!({"error":"Line too long. Split the text into shorter paragraphs."}),
                );
            }
            let mut file = inbox::Pending::new()?;
            file.append(&data)?;
            file.commit_with_flags(a, 0, SENT)?;
        } else if let Some(relay) = a.relay.as_ref() {
            if let Err(e) = relay.send_raw(message.envelope(), &data) {
                return Ok(if e.is_permanent() {
                    json!({"code":"relay_rejected","retryable":false,"error":"Relay rejected the message."})
                } else if e.is_transient() {
                    match outbox::enqueue(&a.addr, to, &data) {
                        Ok(id) => json!({"ok":true,"queued":true,"queue_id":id}),
                        Err(_) => {
                            json!({"code":"queue_full","retryable":false,"error":"Temporary relay failure and the retry queue is full."})
                        }
                    }
                } else {
                    json!({"code":"delivery_unknown","retryable":false,"error":"The relay did not confirm delivery. Check before retrying."})
                });
            }
            let mut file = inbox::Pending::new()?;
            file.append(&data)?;
            if let Err(error) = file.commit_with_flags(a, 0, SENT | ARCHIVE) {
                eprintln!("Accepted outgoing message but could not save sent copy: {error}");
                return Ok(json!({"ok":true,"saved":false}));
            }
        } else {
            return Ok(
                json!({"code":"relay_disabled","retryable":false,"error":"Configure an SMTP relay to send to external addresses."}),
            );
        }
        Ok(json!({"ok":true,"saved":true}))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unconfirmed_delivery_does_not_invite_a_retry() {
        let (status, error) = failure(&StoreError::Unconfirmed);
        assert_eq!(status, "503 Service Unavailable");
        assert_eq!(error["code"], "delivery_unknown");
        assert_eq!(error["retryable"], false);
    }
    #[test]
    fn requires_unambiguous_http_metadata() {
        for name in [
            "Host",
            "Origin",
            "Authorization",
            "X-Session",
            "Content-Length",
            "Content-Type",
        ] {
            let fields = [
                httparse::Header {
                    name,
                    value: b"one",
                },
                httparse::Header {
                    name: &name.to_lowercase(),
                    value: b"two",
                },
            ];
            assert!(allowed_headers(&fields[..1]));
            assert!(!allowed_headers(&fields));
        }
        assert!(!allowed_headers(&[httparse::Header {
            name: "Transfer-Encoding",
            value: b""
        }]));
    }
}
