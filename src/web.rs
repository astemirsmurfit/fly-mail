use super::*;
use mail_parser::MessageParser;
use serde_json::{Value, json};
use std::path::Path;
const PAGE: usize = 40;
const READ: u8 = 1;
const STAR: u8 = 2;
const ARCHIVE: u8 = 4;
const TRASH: u8 = 8;
struct Web {
    app: Arc<App>,
    host: String,
    sessions: Mutex<Vec<(String, Instant)>>,
    changes: Mutex<()>,
}
pub fn start(app: Arc<App>, port: u16) -> Result {
    let l = TcpListener::bind(("127.0.0.1", port))?;
    let host = l.local_addr()?.to_string();
    println!("FlyMail http://{host}");
    let w = Arc::new(Web {
        app,
        host,
        sessions: Mutex::new(vec![]),
        changes: Mutex::new(()),
    });
    for _ in 0..3 {
        let w = w.clone();
        let l = l.try_clone()?;
        std::thread::Builder::new()
            .stack_size(3 * 1024 * 1024)
            .spawn(move || {
                loop {
                    let Ok((mut s, _)) = l.accept() else {
                        std::thread::sleep(Duration::from_millis(300));
                        continue;
                    };
                    let timeout = Some(Duration::from_secs(8));
                    if s.set_read_timeout(timeout).is_ok() && s.set_write_timeout(timeout).is_ok() {
                        let _ = w.handle(&mut s);
                    }
                }
            })?;
    }
    Ok(())
}
fn respond(s: &mut TcpStream, status: &str, mime: &str, data: &[u8]) -> Result {
    write!(
        s,
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; object-src 'none'; form-action 'none'\r\n\r\n",
        data.len()
    )?;
    s.write_all(data)?;
    Ok(())
}
fn flags(path: &Path) -> u8 {
    fs::read(path.with_extension("flags"))
        .ok()
        .and_then(|b| b.first().copied())
        .unwrap_or_default()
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
impl Web {
    fn handle(&self, s: &mut TcpStream) -> Result {
        let mut buf = [0; 8192];
        let mut len = 0;
        let mut h = [httparse::EMPTY_HEADER; 48];
        let mut req = httparse::Request::new(&mut h);
        let start = Instant::now();
        let offset = loop {
            let n = s.read(&mut buf[len..])?;
            if n == 0 || start.elapsed().as_secs() > 12 {
                return Ok(());
            }
            len += n;
            if buf[..len].windows(4).any(|p| p == b"\r\n\r\n") {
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
        if header("host") != self.host || !header("transfer-encoding").is_empty() {
            return Ok(());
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
            (Some("POST"), "/api")
                if header("origin") == format!("http://{}", self.host)
                    && header("content-type") == "application/json" => {}
            _ => return respond(s, "404 Not Found", "text/plain", b"Not found"),
        }
        let size = header("content-length").parse::<usize>()?;
        if size > 262144 || len - offset > size {
            return respond(s, "413 Payload Too Large", "text/plain", b"Too large");
        }
        let mut body = vec![0; size];
        body[..len - offset].copy_from_slice(&buf[offset..len]);
        s.read_exact(&mut body[len - offset..])?;
        let v: Value = serde_json::from_slice(&body)?;
        let op = field(&v, "op");
        let token = header("x-session");
        let mut sessions = self.sessions.lock().unwrap();
        sessions
            .retain(|(_, t)| t.elapsed().as_secs() < self.app.limits.session_hours as u64 * 3600);
        let result = if op == "login" {
            let code = field(&v, "code");
            let file = Path::new("web.once");
            let once = code.len() == 64
                && file
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|t| t.as_secs() < 60)
                && fs::read_to_string(file)
                    .is_ok_and(|val| bool::from(val.trim().as_bytes().ct_eq(code.as_bytes())))
                && fs::remove_file(file).is_ok();
            if !once && !bool::from(self.app.secret.as_bytes().ct_eq(code.as_bytes())) {
                drop(sessions);
                std::thread::sleep(Duration::from_millis(450));
                return respond(s, "401 Unauthorized", "application/json", b"{}");
            }
            let key = format!(
                "{:032x}{:032x}",
                rand::random::<u128>(),
                rand::random::<u128>()
            );
            if sessions.len() >= 12 {
                sessions.remove(0);
            }
            sessions.push((key.clone(), Instant::now()));
            json!({"key":key})
        } else if !sessions
            .iter()
            .any(|(k, _)| bool::from(k.as_bytes().ct_eq(token.as_bytes())))
        {
            return respond(s, "401 Unauthorized", "application/json", b"{}");
        } else if op == "logout" {
            sessions.retain(|(k, _)| k != token);
            json!({})
        } else {
            drop(sessions);
            match self.action(op, &v) {
                Ok(val) => val,
                Err(_) => {
                    json!({"error":"Could not complete the operation. Refresh and retry."})
                }
            }
        };
        respond(
            s,
            "200 OK",
            "application/json",
            &serde_json::to_vec(&result)?,
        )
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
                let f = flags(&m.path);
                if f & (TRASH | ARCHIVE | READ) == 0 {
                    unread += 1
                }
                if !(match folder {
                    "star" => f & STAR != 0 && f & TRASH == 0,
                    "archive" => f & ARCHIVE != 0 && f & TRASH == 0,
                    "trash" => f & TRASH != 0,
                    "unread" => f & (READ | ARCHIVE | TRASH) == 0,
                    _ => f & (ARCHIVE | TRASH) == 0,
                }) {
                    continue;
                }
                if query.is_empty() && (total < offset || items.len() == PAGE) {
                    total += 1;
                    continue;
                }
                let mut bytes = Vec::new();
                let Ok(file) = File::open(&m.path) else {
                    continue;
                };
                file.take(16384).read_to_end(&mut bytes)?;
                let (subject, name, from) = headers(&bytes);
                if !query.is_empty()
                    && !format!("{subject} {name} {from}")
                        .to_lowercase()
                        .contains(&query)
                {
                    continue;
                }
                total += 1;
                if total <= offset || items.len() == PAGE {
                    continue;
                }
                let id = m.path.file_stem().unwrap().to_string_lossy();
                items.push(json!({"id":id,"subject":subject,"name":name,"from":from,"flags":f,"size":m.size}))
            }
            return Ok(
                json!({"items":items,"total":total,"unread":unread,"size":size,"quota":a.limits.mailbox_bytes,"addr":a.addr,"relay":a.relay.is_some()}),
            );
        }
        if op == "send" {
            let to = field(v, "to");
            let subject = field(v, "subject");
            let text = field(v, "body");
            if subject.len() > 600
                || subject.contains(['\r', '\n'])
                || to.contains(['\r', '\n'])
                || text.trim().is_empty()
            {
                return Ok(json!({"error":"Check the subject and message body."}));
            }
            let Ok(dest) = to.parse::<lettre::Address>() else {
                return Ok(json!({"error":"Check the recipient address."}));
            };
            let message = lettre::Message::builder()
                .from(a.addr.parse()?)
                .to(lettre::message::Mailbox::new(None, dest))
                .subject(subject)
                .header(lettre::message::header::ContentType::TEXT_PLAIN)
                .body(text.to_owned())?;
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
                file.commit(a, data.len() as u64)?;
            } else if let Some(relay) = a.relay.as_ref() {
                if relay.send_raw(message.envelope(), &data).is_err() {
                    return Ok(
                        json!({"error":"The relay did not confirm delivery. Check before retrying."}),
                    );
                }
            } else {
                return Ok(
                    json!({"error":"Configure an SMTP relay to send to external addresses."}),
                );
            }
            return Ok(json!({"ok":true}));
        }
        let id = field(v, "id");
        if id.len() != 53 || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return Err("bad id".into());
        }
        let path = Path::new("mail").join(format!("{id}.eml"));
        if !path.is_file() {
            return Err("missing".into());
        }
        if op == "purge" {
            let Ok(_pop) = a.pop.try_lock() else {
                return Ok(json!({"error":"Mailbox busy. Retry after the POP3 session ends."}));
            };
            let _g = self.changes.lock().unwrap();
            let mut usage = a.delivery.lock().unwrap();
            if flags(&path) & TRASH == 0 {
                return Err("not trashed".into());
            }
            let size = path.metadata()?.len();
            fs::remove_file(&path)?;
            let _ = fs::remove_file(path.with_extension("flags"));
            usage.0 = usage.0.saturating_sub(1);
            usage.1 = usage.1.saturating_sub(size);
            #[cfg(unix)]
            File::open("mail")?.sync_all()?;
            return Ok(json!({"ok":true}));
        }
        if op == "flag" {
            let _g = self.changes.lock().unwrap();
            let _store = a.delivery.lock().unwrap();
            if !path.is_file() {
                return Err("missing".into());
            }
            let mask = match field(v, "flag") {
                "read" => READ,
                "star" => STAR,
                "archive" => ARCHIVE,
                "trash" => TRASH,
                _ => return Err("bad flag".into()),
            };
            let f = flags(&path);
            let new = if v["on"] == true { f | mask } else { f & !mask };
            fs::write(path.with_extension("flags"), [new])?;
            return Ok(json!({"flags":new}));
        }
        let bytes = fs::read(path)?;
        if op == "download" {
            return Ok(json!({"eml":STANDARD.encode(&bytes)}));
        }
        if op != "read" {
            return Err("bad action".into());
        }
        let limit = bytes.len().min(1024 * 1024);
        let m = MessageParser::default()
            .parse(&bytes[..limit])
            .ok_or("invalid message")?;
        let body = m.body_text(0).unwrap_or_default();
        let to = m
            .to()
            .and_then(|a| a.first())
            .and_then(|f| f.address())
            .unwrap_or("");
        Ok(
            json!({"body":body.chars().take(100000).collect::<String>(),"truncated":limit<bytes.len()||body.chars().count()>100000,"to":to,"attachments":m.attachments().len()}),
        )
    }
}
