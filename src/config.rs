use super::Result;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::net::{IpAddr, Ipv4Addr};

const KEYS: &str = include_str!("../postbox.conf.example");

pub(crate) struct Config<'a>(HashMap<&'a str, &'a str>);
impl<'a> Config<'a> {
    pub fn parse(text: &'a str) -> Result<Self> {
        let mut values = HashMap::new();
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| format!("Expected KEY=value on line {}", i + 1))?;
            let key = key.trim();
            if key != "IMPORT_MAIL"
                && !KEYS
                    .lines()
                    .any(|l| l.split_once('=').is_some_and(|(k, _)| k == key))
            {
                return Err(format!("Unknown setting on line {}", i + 1).into());
            }
            if values.insert(key, value.trim()).is_some() {
                return Err(format!("Duplicate setting {key}").into());
            }
        }
        let config = Self(values);
        let mut listeners = Vec::new();
        let web_ip: IpAddr = if config.get("WEB_BIND").is_empty() {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        } else {
            config
                .get("WEB_BIND")
                .parse()
                .map_err(|_| "Invalid WEB_BIND IP address")?
        };
        for key in ["MX", "SUBMIT", "POP", "WEB_PORT"] {
            let value = config.get(key);
            if key == "WEB_PORT" && value.is_empty() {
                continue;
            }
            let addr: SocketAddr = if key == "WEB_PORT" {
                SocketAddr::new(
                    web_ip,
                    value.parse::<u16>().map_err(|_| "Invalid WEB_PORT")?,
                )
            } else {
                value
                    .parse()
                    .map_err(|_| format!("Expected IP:port for {key}"))?
            };
            if addr.port() != 0
                && listeners.iter().any(|other: &SocketAddr| {
                    other.port() == addr.port()
                        && other.is_ipv4() == addr.is_ipv4()
                        && (other.ip() == addr.ip()
                            || other.ip().is_unspecified()
                            || addr.ip().is_unspecified())
                })
            {
                return Err(format!("Listener conflict at {key}").into());
            }
            listeners.push(addr);
        }
        if (!config.get("API_TOKEN").is_empty() || !config.get("API_TOKENS").is_empty())
            && config.get("WEB_PORT").is_empty()
        {
            return Err("API_TOKEN and API_TOKENS require WEB_PORT".into());
        }
        Ok(config)
    }
    pub fn get(&self, key: &str) -> &'a str {
        self.0.get(key).copied().unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: &str = "MX=127.0.0.1:25\nSUBMIT=127.0.0.1:465\nPOP=127.0.0.1:995\n";
    #[test]
    fn rejects_ambiguous_settings_without_echoing_values() {
        for extra in [
            "PASSWORD=first\nPASSWORD=secret",
            "UNKNOWN=secret",
            "secret",
            "API_TOKEN=secret",
            "WEB_PORT=995",
            "WEB_PORT=secret",
        ] {
            let result = Config::parse(&format!("{BASE}{extra}")).err().unwrap();
            assert!(!result.to_string().contains("secret"));
        }
    }
    #[test]
    fn accepts_bom_comments_and_equals_in_values() {
        let text = format!("\u{feff}{BASE}# note\nPASSWORD = test=1==");
        assert_eq!(Config::parse(&text).unwrap().get("PASSWORD"), "test=1==");
    }
}
