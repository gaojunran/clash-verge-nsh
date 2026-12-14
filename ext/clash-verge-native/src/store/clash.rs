//! `config.yaml`: the core's settings as the GUI writes them (`docs/p2-runtime.md` §1.2).
//!
//! A copy of upstream's `IClashTemp` (`src-tauri/src/config/clash.rs:16`): a whole
//! YAML mapping rather than a struct, because these are mihomo's keys, not ours.
//! Every read normalizes the ports and the `external-controller` the way `guard()`
//! does, and `ClashInfo` is what P2-D's client connects with.

use std::{
    borrow::Cow,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    str::FromStr as _,
};

use serde::{Deserialize, Serialize};
use serde_yaml_ng::{Mapping, Value};

use super::{dirs::Paths, io};

/// Upstream's `constants::network`.
pub const DEFAULT_EXTERNAL_CONTROLLER: &str = "127.0.0.1:9097";
#[cfg(not(target_os = "windows"))]
pub const DEFAULT_REDIR: u16 = 7895;
#[cfg(target_os = "linux")]
pub const DEFAULT_TPROXY: u16 = 7896;
pub const DEFAULT_MIXED: u16 = 7897;
pub const DEFAULT_SOCKS: u16 = 7898;
pub const DEFAULT_HTTP: u16 = 7899;

/// Upstream's `constants::tun`.
const TUN_DEFAULT_STACK: &str = "mips";
const TUN_DNS_HIJACK: &[&str] = &["any:53"];

#[derive(Default, Debug, Clone)]
pub struct IClashTemp(pub Mapping);

impl IClashTemp {
    /// Reads `<home>/config.yaml`, filling the template's missing keys and a blank
    /// `secret` the way upstream's `new()` does. The caller decides what a broken
    /// file means: `Err` keeps the file as it is.
    pub fn load(paths: &Paths) -> Result<Self, String> {
        let mut map = io::read_mapping(&paths.clash())?;
        for (key, value) in Self::template(paths).0 {
            map.entry(key).or_insert(value);
        }
        if let Some(Value::String(secret)) = map.get_mut("secret")
            && secret.is_empty()
        {
            *secret = "set-your-secret".into();
        }
        Ok(Self(Self::guard(paths, map)))
    }

    pub fn template(paths: &Paths) -> Self {
        let mut map = Mapping::new();
        let mut tun_config = Mapping::new();
        let mut cors_map = Mapping::new();

        tun_config.insert("enable".into(), false.into());
        tun_config.insert("stack".into(), TUN_DEFAULT_STACK.into());
        tun_config.insert("auto-route".into(), true.into());
        tun_config.insert("strict-route".into(), false.into());
        tun_config.insert("auto-detect-interface".into(), true.into());
        tun_config.insert("dns-hijack".into(), TUN_DNS_HIJACK.into());

        #[cfg(not(target_os = "windows"))]
        map.insert("redir-port".into(), DEFAULT_REDIR.into());
        #[cfg(target_os = "linux")]
        map.insert("tproxy-port".into(), DEFAULT_TPROXY.into());

        map.insert("mixed-port".into(), DEFAULT_MIXED.into());
        map.insert("socks-port".into(), DEFAULT_SOCKS.into());
        map.insert("port".into(), DEFAULT_HTTP.into());
        map.insert("log-level".into(), "info".into());
        map.insert("allow-lan".into(), false.into());
        map.insert("ipv6".into(), true.into());
        map.insert("mode".into(), "rule".into());
        map.insert(
            "external-controller".into(),
            DEFAULT_EXTERNAL_CONTROLLER.into(),
        );
        #[cfg(unix)]
        map.insert(
            "external-controller-unix".into(),
            Self::external_controller_ipc(paths).into(),
        );
        #[cfg(windows)]
        map.insert(
            "external-controller-pipe".into(),
            Self::external_controller_ipc(paths).into(),
        );
        map.insert("tun".into(), tun_config.into());
        cors_map.insert("allow-private-network".into(), true.into());
        // Upstream allows the Tauri app's own origins; this app's surface is NSH's
        // web view, and P2-D talks to the core over its socket, so nothing here
        // needs an exception.
        cors_map.insert(
            "allow-origins".into(),
            vec![
                "https://yacd.metacubex.one",
                "https://metacubex.github.io",
                "https://board.zash.run.place",
            ]
            .into(),
        );
        map.insert("secret".into(), "set-your-secret".into());
        map.insert("external-controller-cors".into(), cors_map.into());
        map.insert("unified-delay".into(), true.into());
        Self(map)
    }

    /// Normalizes the ports (0 or unparsable → the default) and the controller
    /// address, so a hand-edited file still yields something the core can bind.
    fn guard(paths: &Paths, mut config: Mapping) -> Mapping {
        #[cfg(not(target_os = "windows"))]
        let redir_port = Self::guard_port_value(&config, "redir-port", DEFAULT_REDIR);
        #[cfg(target_os = "linux")]
        let tproxy_port = Self::guard_port_value(&config, "tproxy-port", DEFAULT_TPROXY);
        let mixed_port = Self::guard_mixed_port(&config);
        let socks_port = Self::guard_socks_port(&config);
        let port = Self::guard_port(&config);

        #[cfg(not(target_os = "windows"))]
        config.insert("redir-port".into(), redir_port.into());
        #[cfg(target_os = "linux")]
        config.insert("tproxy-port".into(), tproxy_port.into());
        config.insert("mixed-port".into(), mixed_port.into());
        config.insert("socks-port".into(), socks_port.into());
        config.insert("port".into(), port.into());
        config.insert(
            "external-controller".into(),
            Self::guard_server_ctrl(&config).into(),
        );

        #[cfg(unix)]
        config.insert(
            "external-controller-unix".into(),
            Self::external_controller_ipc(paths).into(),
        );
        #[cfg(windows)]
        config.insert(
            "external-controller-pipe".into(),
            Self::external_controller_ipc(paths).into(),
        );
        config
    }

    /// The connection parameters a client needs, with the controller's wildcard
    /// address turned into loopback.
    pub fn get_client_info(&self) -> ClashInfo {
        let config = &self.0;
        ClashInfo {
            mixed_port: Self::guard_mixed_port(config),
            socks_port: Self::guard_socks_port(config),
            port: Self::guard_port(config),
            server: Self::guard_client_ctrl(config),
            secret: config.get("secret").and_then(|value| match value {
                Value::String(secret) => Some(secret.clone()),
                Value::Bool(secret) => Some(secret.to_string()),
                Value::Number(secret) => Some(secret.to_string()),
                _ => None,
            }),
        }
    }

    pub fn get_log_level(&self) -> String {
        self.0
            .get("log-level")
            .and_then(Value::as_str)
            .unwrap_or("info")
            .to_owned()
    }

    fn guard_port_value(config: &Mapping, key: &str, default: u16) -> u16 {
        let port = config
            .get(key)
            .and_then(|value| match value {
                Value::String(port) => port.parse().ok(),
                Value::Number(port) => port.as_u64().map(|port| port as u16),
                _ => None,
            })
            .unwrap_or(default);
        if port == 0 { default } else { port }
    }

    fn guard_mixed_port(config: &Mapping) -> u16 {
        Self::guard_port_value(config, "mixed-port", DEFAULT_MIXED)
    }

    fn guard_socks_port(config: &Mapping) -> u16 {
        Self::guard_port_value(config, "socks-port", DEFAULT_SOCKS)
    }

    fn guard_port(config: &Mapping) -> u16 {
        Self::guard_port_value(config, "port", DEFAULT_HTTP)
    }

    fn guard_server_ctrl(config: &Mapping) -> String {
        config
            .get("external-controller")
            .and_then(|value| {
                let value = value.as_str()?.trim();
                let value = match value.starts_with(':') {
                    true => Cow::Owned(format!("127.0.0.1{value}")),
                    false => Cow::Borrowed(value),
                };
                SocketAddr::from_str(&value)
                    .ok()
                    .map(|socket| socket.to_string())
            })
            .unwrap_or_else(|| DEFAULT_EXTERNAL_CONTROLLER.into())
    }

    fn guard_client_ctrl(config: &Mapping) -> String {
        let value = Self::guard_server_ctrl(config);
        match SocketAddr::from_str(&value) {
            Ok(mut socket) => {
                if socket.ip().is_unspecified() {
                    socket.set_ip(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)));
                }
                socket.to_string()
            }
            Err(_) => DEFAULT_EXTERNAL_CONTROLLER.into(),
        }
    }

    /// The socket the core serves its API on, in this app home; it is always the
    /// current path, so the file and the running core agree.
    fn external_controller_ipc(paths: &Paths) -> String {
        paths.core_ipc().to_string_lossy().into_owned()
    }
}

#[derive(Default, Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct ClashInfo {
    /// clash core port
    pub mixed_port: u16,
    pub socks_port: u16,
    pub port: u16,
    /// same as `external-controller`
    pub server: String,
    /// clash secret
    pub secret: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::{ClashInfo, IClashTemp};
    use crate::store::dirs::Paths;
    use serde_yaml_ng::{Mapping, Value};

    fn client_info(mixed_port: impl Into<Value>, controller: impl Into<Value>) -> ClashInfo {
        let mut map = Mapping::new();
        map.insert("mixed-port".into(), mixed_port.into());
        map.insert("external-controller".into(), controller.into());
        IClashTemp(IClashTemp::guard(&Paths::at("/tmp/app"), map)).get_client_info()
    }

    // Upstream's own table (`config/clash.rs:284`), so the copy is checked
    // against the behaviour it claims to share.
    #[test]
    fn ports_and_the_controller_are_normalized() {
        let default = ClashInfo {
            mixed_port: 7897,
            socks_port: 7898,
            port: 7899,
            server: "127.0.0.1:9097".into(),
            secret: None,
        };
        assert_eq!(client_info("", ""), default);
        assert_eq!(
            client_info(65537, ""),
            ClashInfo {
                mixed_port: 1,
                ..default.clone()
            }
        );
        assert_eq!(
            client_info(8888, "127.0.0.1:8888"),
            ClashInfo {
                mixed_port: 8888,
                server: "127.0.0.1:8888".into(),
                ..default.clone()
            }
        );
        assert_eq!(
            client_info(8888, "   :98888 "),
            ClashInfo {
                mixed_port: 8888,
                ..default.clone()
            }
        );
        assert_eq!(
            client_info(8888, "0.0.0.0:8080"),
            ClashInfo {
                mixed_port: 8888,
                server: "127.0.0.1:8080".into(),
                ..default.clone()
            }
        );
        assert_eq!(
            client_info(8888, "192.168.1.1:80800"),
            ClashInfo {
                mixed_port: 8888,
                ..default.clone()
            }
        );
    }
}
