use crate::{Error, Result};
use std::net::IpAddr;

#[derive(Debug, PartialEq, Eq)]
pub struct Listening {
    pub host: String,
    pub port: u16,
    pub trust_proxy: bool,
}

impl Listening {
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let flag = |key: &str| match get(key).as_deref() {
            None | Some("" | "0") => Ok(false),
            Some("1") => Ok(true),
            _ => Err(Error::Internal),
        };
        let caddy = flag("MC_BEHIND_CADDY")?;
        let trust_proxy = flag("MC_TRUST_PROXY")? || caddy;
        let value = get("PORT").unwrap_or_else(|| "8080".to_owned());
        if value.len() > 5 || !value.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Internal);
        }
        let port = value
            .parse::<u16>()
            .ok()
            .filter(|v| *v > 0)
            .ok_or(Error::Internal)?;
        let host = get("HOST")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| if caddy { "0.0.0.0" } else { "127.0.0.1" }.to_owned());
        // Only local nginx or the isolated Caddy network may supply X-Real-IP.
        if trust_proxy && !caddy && !matches!(host.as_str(), "127.0.0.1" | "::1" | "localhost") {
            return Err(Error::Internal);
        }
        Ok(Self {
            host,
            port,
            trust_proxy,
        })
    }
}

pub fn client_key(address: &str) -> String {
    let bare = address.split('%').next().unwrap_or_default();
    match bare.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => v4.to_string(),
        Ok(IpAddr::V6(v6)) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return mapped.to_string();
            }
            let [a, b, c, d, ..] = v6.segments();
            format!("{a:x}:{b:x}:{c:x}:{d:x}::/64")
        }
        Err(_) => address.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn settings(items: &[(&str, &str)]) -> Result<Listening> {
        Listening::from_env(|name| {
            items
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, s)| (*s).to_owned())
        })
    }
    #[test]
    fn proxy_is_opt_in_and_its_default_bind_address_is_local() {
        let local = settings(&[]).unwrap();
        assert_eq!(
            local,
            Listening {
                host: "127.0.0.1".into(),
                port: 8080,
                trust_proxy: false
            }
        );
        assert_eq!(
            settings(&[("MC_TRUST_PROXY", ""), ("HOST", "")]).unwrap(),
            local
        );
        assert_eq!(
            settings(&[("MC_BEHIND_CADDY", "1")]).unwrap(),
            Listening {
                host: "0.0.0.0".into(),
                port: 8080,
                trust_proxy: true
            }
        );
        for host in ["0.0.0.0", "::", "10.0.0.5"] {
            assert!(settings(&[("MC_TRUST_PROXY", "1"), ("HOST", host)]).is_err());
        }
        for host in ["127.0.0.1", "::1", "localhost"] {
            assert!(
                settings(&[("MC_TRUST_PROXY", "1"), ("HOST", host)])
                    .unwrap()
                    .trust_proxy
            );
        }
        assert!(settings(&[("MC_TRUST_PROXY", "yes")]).is_err());
        for port in [
            "", "0", "0x50", "1e3", "65536", "123456", " 80", "+80", "-1",
        ] {
            assert!(settings(&[("PORT", port)]).is_err());
        }
        assert_eq!(settings(&[("PORT", "65535")]).unwrap().port, 65535);
    }
    #[test]
    fn client_addresses_preserve_the_previous_nearby_and_rate_limit_keys() {
        assert_eq!(
            client_key("2001:0db8:0001:0002:ffff:ffff:ffff:ffff"),
            "2001:db8:1:2::/64"
        );
        assert_eq!(
            client_key("2001:db8:1:2::"),
            client_key("2001:DB8:1:2:3:4:5:6%en0")
        );
        assert_ne!(client_key("2001:db8:1:2::1"), client_key("2001:db8:1:3::1"));
        assert_eq!(client_key("::1"), client_key("::2"));
        assert_eq!(client_key("::ffff:192.0.2.1"), client_key("192.0.2.1"));
        assert_ne!(client_key("192.0.2.1"), client_key("192.0.2.2"));
    }
}
