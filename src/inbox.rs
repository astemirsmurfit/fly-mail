use super::*;
use std::path::PathBuf;
pub(super) struct Msg {
    pub(super) path: PathBuf,
    pub(super) size: u64,
    deleted: bool,
}
pub(super) fn list() -> io::Result<Vec<Msg>> {
    let mut files = vec![];
    for e in fs::read_dir("mail")? {
        let e = e?;
        if e.path().extension().is_some_and(|x| x == "eml") && e.file_type()?.is_file() {
            if files.len() >= limits::MAX_FILES {
                return Err(io::Error::other("Mailbox over limit"));
            }
            files.push(Msg {
                path: e.path(),
                size: e.metadata()?.len(),
                deleted: false,
            })
        }
    }
    files.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}
pub(super) fn usage() -> Result<(usize, u64)> {
    let files = list()?;
    Ok((files.len(), files.iter().map(|m| m.size).sum()))
}
// A partial message is never visible to POP. Only one server owns the directory.
pub(super) fn cleanup() -> Result {
    for entry in fs::read_dir("mail")? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if entry.file_type()?.is_file() && name.starts_with(".postbox-") && name.ends_with(".part")
        {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}
pub(super) struct Pending {
    pub(super) path: PathBuf,
    writer: Option<BufWriter<File>>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        drop(self.writer.take());
        let _ = fs::remove_file(&self.path);
    }
}
impl Pending {
    pub(super) fn new() -> io::Result<Self> {
        let path = PathBuf::from(format!(
            "mail/.postbox-{:032x}.part",
            rand::random::<u128>()
        ));
        let f = File::create_new(&path)?;
        Ok(Self {
            path,
            writer: Some(BufWriter::with_capacity(32768, f)),
        })
    }
    pub(super) fn append(&mut self, chunk: &[u8]) -> io::Result<()> {
        self.writer.as_mut().unwrap().write_all(chunk)
    }
    pub(super) fn commit(mut self, a: &App, size: u64) -> Result {
        let mut f = self.writer.take().unwrap();
        f.flush()?;
        f.get_ref().sync_all()?;
        drop(f);
        let mut usage = a.delivery.lock().unwrap();
        if !a.limits.accepts(usage.0, usage.1, size) {
            return Err("full".into());
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_micros();
        fs::rename(
            &self.path,
            format!("mail/{now:020}-{:032x}.eml", rand::random::<u128>()),
        )?;
        usage.0 += 1;
        usage.1 += size;
        #[cfg(unix)]
        File::open("mail")?.sync_all()?;
        Ok(())
    }
}
pub(super) fn pop(a: &App, c: &mut Channel) -> Result {
    say(c, "+OK FlyMail")?;
    let mut user = String::new();
    let mut files = vec![];
    let mut guard = None;
    let start = Instant::now();
    while start.elapsed().as_secs() < 900 {
        let (op, arg) = command(c)?;
        let (number, body_lines) = if op == "TOP" {
            let Some((number, count)) = arg.split_once(' ') else {
                say(c, "-ERR Expected message number and line count")?;
                continue;
            };
            let Ok(count) = count.parse::<usize>() else {
                say(c, "-ERR Invalid line count")?;
                continue;
            };
            (number, Some(count))
        } else {
            (arg.as_str(), None)
        };
        let index = number
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .filter(|&i| files.get(i).is_some_and(|m: &Msg| !m.deleted));
        match op.as_str() {
            "CAPA" => say(c, "+OK\r\nUSER\r\nUIDL\r\nTOP\r\n.")?,
            "QUIT" => {
                let mut usage = a.delivery.lock().unwrap();
                for m in files.iter().filter(|m| m.deleted) {
                    if fs::remove_file(&m.path).is_err() {
                        drop(usage);
                        say(c, "-ERR Delete failed")?;
                        return Ok(());
                    }
                    let _ = fs::remove_file(m.path.with_extension("flags"));
                    usage.0 -= 1;
                    usage.1 -= m.size;
                }
                drop(usage);
                say(c, "+OK Bye")?;
                return Ok(());
            }
            "USER" if guard.is_none() => {
                user = arg;
                say(c, "+OK")?
            }
            "PASS" if guard.is_none() => {
                if !a.auth(user.as_bytes(), arg.as_bytes()) {
                    say(c, "-ERR Login failed")?;
                    return Ok(());
                }
                let Ok(g) = a.pop.try_lock() else {
                    say(c, "-ERR Mailbox busy")?;
                    return Ok(());
                };
                guard = Some(g);
                let _snapshot = a.delivery.lock().unwrap();
                files = list()?;
                drop(_snapshot);
                say(c, "+OK")?
            }
            _ if guard.is_none() => say(c, "-ERR Login required")?,
            "STAT" => {
                let live = files.iter().filter(|m| !m.deleted);
                say(
                    c,
                    &format!(
                        "+OK {} {}",
                        live.clone().count(),
                        live.map(|m| m.size).sum::<u64>()
                    ),
                )?
            }
            "LIST" | "UIDL" => {
                if !arg.is_empty() && index.is_none() {
                    say(c, "-ERR No message")?;
                    continue;
                }
                let mut out = BufWriter::new(c.get_mut());
                if index.is_none() {
                    write!(out, "+OK\r\n")?
                }
                for (i, m) in files.iter().enumerate() {
                    if m.deleted || index.is_some_and(|j| j != i) {
                        continue;
                    }
                    let val = if op == "LIST" {
                        m.size.to_string()
                    } else {
                        m.path.file_stem().unwrap().to_string_lossy().into_owned()
                    };
                    write!(
                        out,
                        "{}{} {val}\r\n",
                        if index.is_some() { "+OK " } else { "" },
                        i + 1
                    )?
                }
                if index.is_none() {
                    write!(out, ".\r\n")?
                }
                out.flush()?
            }
            "RETR" | "TOP" if index.is_some() => {
                let mut f = BufReader::new(File::open(&files[index.unwrap()].path)?);
                say(c, "+OK")?;
                stream_message(&mut f, &mut BufWriter::new(c.get_mut()), body_lines)?;
            }
            "DELE" if index.is_some() => {
                files[index.unwrap()].deleted = true;
                say(c, "+OK")?
            }
            "RSET" => {
                for m in &mut files {
                    m.deleted = false
                }
                say(c, "+OK")?
            }
            "NOOP" => say(c, "+OK")?,
            _ => say(c, "-ERR Invalid command or message")?,
        }
    }
    Ok(())
}

// POP3 TOP always includes the header/body separator, even for a zero-line preview.
fn stream_message(
    input: &mut impl BufRead,
    output: &mut impl Write,
    mut remaining: Option<usize>,
) -> io::Result<()> {
    let mut line = Vec::with_capacity(2049);
    let mut headers = true;
    while (headers || remaining != Some(0)) && !input.fill_buf()?.is_empty() {
        read_line_into(input, &mut line)?;
        if headers {
            if line == b"\r\n" {
                headers = false
            }
        } else if let Some(count) = &mut remaining {
            *count -= 1
        }
        if line.starts_with(b".") {
            output.write_all(b".")?
        }
        output.write_all(&line)?;
    }
    output.write_all(b".\r\n")?;
    output.flush()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pop_previews_preserve_headers_line_endings_and_dot_stuffing() {
        let original = b"Subject: sample\r\n\tcontinued\r\n\r\n.first\r\nlast\r\n";
        for (count, expected) in [
            (Some(0), ""),
            (Some(1), "..first\r\n"),
            (Some(9), "..first\r\nlast\r\n"),
            (None, "..first\r\nlast\r\n"),
        ] {
            let mut output = vec![];
            stream_message(&mut original.as_slice(), &mut output, count).unwrap();
            assert_eq!(
                output,
                format!("Subject: sample\r\n\tcontinued\r\n\r\n{expected}.\r\n").as_bytes()
            );
        }
    }
}
