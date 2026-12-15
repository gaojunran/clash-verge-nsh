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

/// Which keys a patch touches decides how a running core takes it (`docs/p3-plan.md` §4).
/// Ports, the controller address and the secret only change on a restart: a hot reload
/// keeps the listeners and those values belong to the process that bound them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreEffect {
    Reload,
    Restart,
}

impl CoreEffect {
    pub fn for_patch(patch: &Mapping) -> Self {
        let restart = patch
            .keys()
            .filter_map(Value::as_str)
            .any(|key| RESTART_KEYS.contains(&key));
        if restart { Self::Restart } else { Self::Reload }
    }
}

/// The keys the settings surface may change; anything else is refused rather than
/// written into a mapping whose other keys are mihomo's own.
const PATCH_KEYS: &[&str] = &[
    "mixed-port",
    "socks-port",
    "port",
    "redir-port",
    "tproxy-port",
    "log-level",
    "allow-lan",
    "ipv6",
    "unified-delay",
    "mode",
    "external-controller",
    "secret",
    "dns",
    "tun",
];

/// Keys mihomo applies when it binds or authenticates, not on `PUT /configs`.
const RESTART_KEYS: &[&str] = &[
    "secret",
    "external-controller",
    "mixed-port",
    "socks-port",
    "port",
    "redir-port",
    "tproxy-port",
];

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

    /// Merges a settings patch into the layer, refusing keys the settings surface
    /// does not own and values mihomo cannot use. Every entry is checked before
    /// any is written, so a rejected patch leaves the mapping as it was.
    pub fn patch_config(&mut self, patch: &Mapping) -> Result<(), String> {
        for (key, value) in patch {
            let key = key
                .as_str()
                .ok_or_else(|| "patchClashConfig: every key must be a string".to_owned())?;
            if !PATCH_KEYS.contains(&key) {
                return Err(format!(
                    "patchClashConfig: \"{key}\" is not an editable Clash setting"
                ));
            }
            Self::validate_value(key, value)?;
        }
        for (key, value) in patch {
            if key.as_str() == Some("dns") && matches!(value, Value::Null) {
                self.0.remove(key);
                continue;
            }
            if key.as_str() == Some("tun") {
                let Value::Mapping(update) = value else {
                    continue;
                };
                let entry = self
                    .0
                    .entry("tun".into())
                    .or_insert_with(|| Value::Mapping(Mapping::new()));
                if !matches!(entry, Value::Mapping(_)) {
                    *entry = Value::Mapping(Mapping::new());
                }
                if let Value::Mapping(tun) = entry {
                    for (key, value) in update {
                        tun.insert(key.clone(), value.clone());
                    }
                }
                continue;
            }
            let value = match (key.as_str(), value) {
                (Some("external-controller"), Value::String(address)) => {
                    let address = address.trim();
                    if address.is_empty() {
                        Value::from("")
                    } else if address.starts_with(':') {
                        Value::from(format!("127.0.0.1{address}"))
                    } else {
                        Value::from(address)
                    }
                }
                _ => value.clone(),
            };
            self.0.insert(key.clone(), value);
        }
        Ok(())
    }

    /// Ensures the layer carries the upstream TUN template (D6: the TUN
    /// switch writes this default section; advanced fields stay untouched when
    /// already present so a hand-edited config.yaml is not overwritten).
    pub fn ensure_tun_defaults(&mut self) {
        let mut tun = match self.0.remove("tun") {
            Some(Value::Mapping(map)) => map,
            _ => Mapping::new(),
        };
        tun.entry("enable".into()).or_insert(false.into());
        tun.entry("stack".into())
            .or_insert(TUN_DEFAULT_STACK.into());
        tun.entry("auto-route".into()).or_insert(true.into());
        tun.entry("strict-route".into()).or_insert(false.into());
        tun.entry("auto-detect-interface".into())
            .or_insert(true.into());
        tun.entry("dns-hijack".into())
            .or_insert_with(|| TUN_DNS_HIJACK.into());
        self.0.insert("tun".into(), tun.into());
    }

    /// Removes the TUN section from the layer when the switch is turned off.
    pub fn remove_tun(&mut self) {
        self.0.remove("tun");
    }

    /// Upstream's default `dns` section (`src-tauri/src/utils/init.rs:339-414`),
    /// used when DNS overwrite is switched on.
    pub fn default_dns_config() -> Mapping {
        let strings = |values: &[&str]| {
            Value::Sequence(values.iter().map(|value| Value::from(*value)).collect())
        };
        let mut fallback_filter = Mapping::new();
        fallback_filter.insert("geoip".into(), true.into());
        fallback_filter.insert("geoip-code".into(), "CN".into());
        fallback_filter.insert("ipcidr".into(), strings(&["240.0.0.0/4", "0.0.0.0/32"]));
        fallback_filter.insert(
            "domain".into(),
            strings(&["+.google.com", "+.facebook.com", "+.youtube.com"]),
        );

        let mut dns = Mapping::new();
        dns.insert("enable".into(), true.into());
        dns.insert("ipv6".into(), true.into());
        dns.insert("listen".into(), ":53".into());
        dns.insert("enhanced-mode".into(), "fake-ip".into());
        dns.insert("fake-ip-range".into(), "198.18.0.1/16".into());
        dns.insert("fake-ip-range6".into(), "fdfe:dcba:9876::1/64".into());
        dns.insert("fake-ip-filter-mode".into(), "blacklist".into());
        dns.insert("prefer-h3".into(), false.into());
        dns.insert("respect-rules".into(), false.into());
        dns.insert("use-hosts".into(), false.into());
        dns.insert("use-system-hosts".into(), false.into());
        dns.insert(
            "fake-ip-filter".into(),
            strings(&[
                "*.lan",
                "*.local",
                "*.arpa",
                "time.*.com",
                "ntp.*.com",
                "+.market.xiaomi.com",
                "localhost.ptlogin2.qq.com",
                "*.msftncsi.com",
                "www.msftconnecttest.com",
            ]),
        );
        dns.insert(
            "default-nameserver".into(),
            strings(&[
                "system",
                "223.6.6.6",
                "8.8.8.8",
                "2400:3200::1",
                "2001:4860:4860::8888",
            ]),
        );
        dns.insert(
            "nameserver".into(),
            strings(&[
                "8.8.8.8",
                "https://doh.pub/dns-query",
                "https://dns.alidns.com/dns-query",
            ]),
        );
        dns.insert("fallback".into(), Value::Sequence(Vec::new()));
        dns.insert("nameserver-policy".into(), Mapping::new().into());
        dns.insert(
            "proxy-server-nameserver".into(),
            Value::Sequence(Vec::new()),
        );
        dns.insert("direct-nameserver".into(), Value::Sequence(Vec::new()));
        dns.insert("direct-nameserver-follow-policy".into(), false.into());
        dns.insert("fallback-filter".into(), fallback_filter.into());
        dns
    }

    /// The default DNS patch as JSON (`{"dns": {...}}`), ready for
    /// `patchClashConfig` when the DNS overwrite switch turns on.
    pub fn default_dns_json() -> String {
        let mut root = Mapping::new();
        root.insert("dns".into(), Self::default_dns_config().into());
        Self(root).to_json_string()
    }

    /// Makes the existing DNS section compatible with TUN: fake-ip enabled
    /// with the default ranges, keeping hand-edited nameservers.
    pub fn ensure_dns_fake_ip(&mut self) {
        let Some(Value::Mapping(dns)) = self.0.get_mut("dns") else {
            return;
        };
        dns.insert("enable".into(), true.into());
        dns.insert("enhanced-mode".into(), "fake-ip".into());
        dns.entry("fake-ip-range".into())
            .or_insert("198.18.0.1/16".into());
        dns.entry("fake-ip-range6".into())
            .or_insert("fdfe:dcba:9876::1/64".into());
    }

    /// Parses the JSON object a patch call sends into the YAML mapping the layer holds.
    pub fn patch_from_json(json: &str) -> Result<Mapping, String> {
        let value: serde_json::Value =
            serde_json::from_str(json).map_err(|error| format!("patchClashConfig: {error}"))?;
        let object = value
            .as_object()
            .ok_or_else(|| "patchClashConfig: expected a JSON object".to_owned())?;
        let mut patch = Mapping::new();
        for (key, value) in object {
            patch.insert(key.clone().into(), Self::json_to_yaml(value));
        }
        Ok(patch)
    }

    /// The whole layer as JSON, so the settings page reads every key it shows
    /// from one shape.
    pub fn to_json_string(&self) -> String {
        let mut object = serde_json::Map::new();
        for (key, value) in &self.0 {
            let key = match key {
                Value::String(key) => key.clone(),
                other => serde_yaml_ng::to_string(other)
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
            };
            object.insert(key, Self::yaml_to_json(value));
        }
        serde_json::Value::Object(object).to_string()
    }

    fn validate_value(key: &str, value: &Value) -> Result<(), String> {
        match key {
            "mixed-port" | "socks-port" | "port" | "redir-port" | "tproxy-port" => {
                let port = value.as_u64().filter(|port| (1..=65535).contains(port));
                match port {
                    Some(_) => Ok(()),
                    None => Err(format!(
                        "patchClashConfig: \"{key}\" must be a port number from 1 to 65535"
                    )),
                }
            }
            "log-level" => match value.as_str() {
                Some("debug" | "info" | "warning" | "error" | "silent") => Ok(()),
                _ => Err(
                    "patchClashConfig: \"log-level\" must be one of debug, info, warning, error, silent"
                        .into(),
                ),
            },
            "allow-lan" | "ipv6" | "unified-delay" => match value.as_bool() {
                Some(_) => Ok(()),
                None => Err(format!(
                    "patchClashConfig: \"{key}\" must be true or false"
                )),
            },
            "mode" => match value.as_str() {
                Some("rule" | "global" | "direct") => Ok(()),
                _ => Err("patchClashConfig: \"mode\" must be rule, global or direct".into()),
            },
            "external-controller" => {
                let Some(address) = value.as_str() else {
                    return Err(
                        "patchClashConfig: \"external-controller\" must be a host:port string"
                            .into(),
                    );
                };
                let address = address.trim();
                if address.is_empty() {
                    return Ok(());
                }
                let candidate = match address.starts_with(':') {
                    true => format!("127.0.0.1{address}"),
                    false => address.to_owned(),
                };
                SocketAddr::from_str(&candidate).map(|_| ()).map_err(|_| {
                    format!("patchClashConfig: \"{address}\" is not a host:port address")
                })
            }
            "secret" => match value.as_str() {
                Some(_) => Ok(()),
                None => Err("patchClashConfig: \"secret\" must be a string".into()),
            },
            "dns" => match value {
                Value::Null => Ok(()),
                Value::Mapping(dns) => Self::validate_dns(dns),
                _ => Err("patchClashConfig: \"dns\" must be a mapping or null".into()),
            },
            "tun" => match value {
                Value::Mapping(tun) => Self::validate_tun(tun),
                _ => Err("patchClashConfig: \"tun\" must be a mapping".into()),
            },
            _ => Err(format!(
                "patchClashConfig: \"{key}\" is not an editable Clash setting"
            )),
        }
    }

    fn validate_tun(tun: &Mapping) -> Result<(), String> {
        let invalid = |key: &str, expected: &str| {
            format!("patchClashConfig: \"tun.{key}\" must be {expected}")
        };
        for (key, value) in tun {
            let key = key
                .as_str()
                .ok_or_else(|| "patchClashConfig: every tun key must be a string".to_owned())?;
            match key {
                "stack" => match value.as_str() {
                    Some("system" | "gvisor" | "mixed") => {}
                    _ => return Err(invalid(key, "system, gvisor or mixed")),
                },
                "device" => {
                    let valid = value.as_str().is_some_and(|device| {
                        !device.is_empty()
                            && device.len() <= 15
                            && !device.chars().any(|c| c.is_whitespace() || c.is_control())
                    });
                    if !valid {
                        return Err(invalid(key, "a 1-15 character interface name"));
                    }
                }
                "auto-route" | "auto-detect-interface" | "strict-route" => {
                    if value.as_bool().is_none() {
                        return Err(invalid(key, "true or false"));
                    }
                }
                "dns-hijack" => {
                    let valid = value.as_sequence().is_some_and(|items| {
                        items.iter().all(|item| {
                            item.as_str().is_some_and(|item| {
                                !item.is_empty()
                                    && item.chars().all(|c| !c.is_whitespace() && !c.is_control())
                            })
                        })
                    });
                    if !valid {
                        return Err(invalid(key, "a list of non-empty strings"));
                    }
                }
                "mtu" => {
                    let valid = value
                        .as_u64()
                        .is_some_and(|mtu| (576..=65535).contains(&mtu));
                    if !valid {
                        return Err(invalid(key, "an integer from 576 to 65535"));
                    }
                }
                _ => {
                    return Err(format!(
                        "patchClashConfig: \"tun.{key}\" is not an editable TUN setting"
                    ));
                }
            }
        }
        Ok(())
    }

    fn validate_dns(dns: &Mapping) -> Result<(), String> {
        let invalid = |key: &str, expected: &str| {
            format!("patchClashConfig: \"dns.{key}\" must be {expected}")
        };
        for (key, value) in dns {
            let key = key
                .as_str()
                .ok_or_else(|| "patchClashConfig: every dns key must be a string".to_owned())?;
            match key {
                "enable"
                | "ipv6"
                | "prefer-h3"
                | "respect-rules"
                | "use-hosts"
                | "use-system-hosts"
                | "direct-nameserver-follow-policy" => {
                    if value.as_bool().is_none() {
                        return Err(invalid(key, "true or false"));
                    }
                }
                "listen" | "fake-ip-range" | "fake-ip-range6" => {
                    if value.as_str().is_none() {
                        return Err(invalid(key, "a string"));
                    }
                }
                "enhanced-mode" => match value.as_str() {
                    Some("fake-ip" | "redir-host") => {}
                    _ => return Err(invalid(key, "fake-ip or redir-host")),
                },
                "fake-ip-filter-mode" => match value.as_str() {
                    Some("blacklist" | "whitelist") => {}
                    _ => return Err(invalid(key, "blacklist or whitelist")),
                },
                "fake-ip-filter"
                | "default-nameserver"
                | "nameserver"
                | "fallback"
                | "proxy-server-nameserver"
                | "direct-nameserver" => {
                    let valid = value
                        .as_sequence()
                        .is_some_and(|items| items.iter().all(|item| item.as_str().is_some()));
                    if !valid {
                        return Err(invalid(key, "a list of strings"));
                    }
                }
                "nameserver-policy" | "fallback-filter" => {
                    if value.as_mapping().is_none() {
                        return Err(invalid(key, "a mapping"));
                    }
                }
                _ => {
                    return Err(format!(
                        "patchClashConfig: \"dns.{key}\" is not an editable DNS setting"
                    ));
                }
            }
        }
        Ok(())
    }

    fn json_to_yaml(value: &serde_json::Value) -> Value {
        match value {
            serde_json::Value::Null => Value::Null,
            serde_json::Value::Bool(value) => (*value).into(),
            serde_json::Value::Number(number) => {
                if let Some(value) = number.as_u64() {
                    value.into()
                } else if let Some(value) = number.as_i64() {
                    value.into()
                } else {
                    number.as_f64().unwrap_or_default().into()
                }
            }
            serde_json::Value::String(value) => value.clone().into(),
            serde_json::Value::Array(values) => {
                Value::Sequence(values.iter().map(Self::json_to_yaml).collect())
            }
            serde_json::Value::Object(object) => {
                let mut map = Mapping::new();
                for (key, value) in object {
                    map.insert(key.clone().into(), Self::json_to_yaml(value));
                }
                Value::Mapping(map)
            }
        }
    }

    fn yaml_to_json(value: &Value) -> serde_json::Value {
        match value {
            Value::Null => serde_json::Value::Null,
            Value::Bool(value) => (*value).into(),
            Value::Number(number) => {
                if let Some(value) = number.as_u64() {
                    value.into()
                } else if let Some(value) = number.as_i64() {
                    value.into()
                } else {
                    number
                        .as_f64()
                        .and_then(serde_json::Number::from_f64)
                        .map_or(serde_json::Value::Null, Into::into)
                }
            }
            Value::String(value) => value.clone().into(),
            Value::Sequence(values) => {
                serde_json::Value::Array(values.iter().map(Self::yaml_to_json).collect())
            }
            Value::Mapping(map) => {
                let mut object = serde_json::Map::new();
                for (key, value) in map {
                    let key = match key {
                        Value::String(key) => key.clone(),
                        other => serde_yaml_ng::to_string(other)
                            .unwrap_or_default()
                            .trim()
                            .to_owned(),
                    };
                    object.insert(key, Self::yaml_to_json(value));
                }
                serde_json::Value::Object(object)
            }
            _ => serde_json::Value::Null,
        }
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
    use super::{ClashInfo, CoreEffect, IClashTemp};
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

    #[test]
    fn a_patch_writes_only_whitelisted_keys_with_valid_values() {
        let paths = Paths::at("/tmp/app");
        let mut clash = IClashTemp::template(&paths);
        let patch = IClashTemp::patch_from_json(
            r#"{
                "mixed-port": 7890,
                "log-level": "debug",
                "allow-lan": true,
                "ipv6": false,
                "unified-delay": false,
                "mode": "global",
                "external-controller": ":9099",
                "secret": "new-secret"
            }"#,
        )
        .expect("the patch parses");

        clash.patch_config(&patch).expect("the patch is writable");

        assert_eq!(clash.0.get("mixed-port"), Some(&7890u64.into()));
        assert_eq!(clash.0.get("log-level"), Some(&Value::from("debug")));
        assert_eq!(clash.0.get("allow-lan"), Some(&Value::Bool(true)));
        assert_eq!(clash.0.get("ipv6"), Some(&Value::Bool(false)));
        assert_eq!(clash.0.get("unified-delay"), Some(&Value::Bool(false)));
        assert_eq!(clash.0.get("mode"), Some(&Value::from("global")));
        assert_eq!(
            clash.0.get("external-controller"),
            Some(&Value::from("127.0.0.1:9099")),
            "a port-only controller address is normalized like upstream"
        );
        assert_eq!(clash.0.get("secret"), Some(&Value::from("new-secret")));
        let json: serde_json::Value =
            serde_json::from_str(&clash.to_json_string()).expect("the layer is JSON");
        assert_eq!(json["mixed-port"], 7890);
        assert_eq!(json["log-level"], "debug");
    }

    #[test]
    fn an_unknown_key_or_bad_value_is_refused_without_writing_anything() {
        let paths = Paths::at("/tmp/app");
        let before = IClashTemp::template(&paths);
        let invalid = [
            (r#"{"dns": {"enable": "yes"}}"#, "true or false"),
            (
                r#"{"dns": {"enhanced-mode": "direct"}}"#,
                "fake-ip or redir-host",
            ),
            (r#"{"dns": {"nameserver": [53]}}"#, "a list of strings"),
            (
                r#"{"dns": {"unknown-key": true}}"#,
                "not an editable DNS setting",
            ),
            (r#"{"dns": 42}"#, "a mapping or null"),
            (r#"{"mixed-port": 0}"#, "port number"),
            (r#"{"mixed-port": 70000}"#, "port number"),
            (r#"{"mixed-port": "7890"}"#, "port number"),
            (r#"{"log-level": "trace"}"#, "log-level"),
            (r#"{"allow-lan": "true"}"#, "true or false"),
            (r#"{"mode": "script"}"#, "mode"),
            (r#"{"external-controller": "localhost"}"#, "host:port"),
            (r#"{"secret": 42}"#, "secret"),
            (
                r#"{"log-level": "debug", "tun": {"unknown": true}}"#,
                "not an editable TUN setting",
            ),
        ];
        for (json, expected) in invalid {
            let mut clash = before.clone();
            let patch = IClashTemp::patch_from_json(json).expect("valid JSON");
            let error = clash
                .patch_config(&patch)
                .expect_err("the invalid patch is refused");
            assert!(error.contains(expected), "{json} → {error}");
            assert!(
                clash.0 == before.0,
                "a refused patch leaves the layer unchanged: {json}"
            );
        }
    }

    #[test]
    fn the_default_dns_patch_matches_upstream_and_null_removes_the_section() {
        let paths = Paths::at("/tmp/app");
        let mut clash = IClashTemp::template(&paths);
        let patch = IClashTemp::patch_from_json(&IClashTemp::default_dns_json())
            .expect("the default DNS patch parses");
        clash
            .patch_config(&patch)
            .expect("the default DNS patch is accepted");
        let dns = clash
            .0
            .get("dns")
            .and_then(Value::as_mapping)
            .expect("dns section");
        assert_eq!(dns.get("enable"), Some(&Value::Bool(true)));
        assert_eq!(dns.get("enhanced-mode"), Some(&Value::from("fake-ip")));
        assert_eq!(
            dns.get("fake-ip-range"),
            Some(&Value::from("198.18.0.1/16"))
        );
        assert_eq!(dns.get("listen"), Some(&Value::from(":53")));
        assert_eq!(
            dns.get("default-nameserver"),
            Some(&Value::Sequence(vec![
                "system".into(),
                "223.6.6.6".into(),
                "8.8.8.8".into(),
                "2400:3200::1".into(),
                "2001:4860:4860::8888".into(),
            ]))
        );

        let remove = IClashTemp::patch_from_json(r#"{"dns": null}"#).expect("valid JSON");
        clash.patch_config(&remove).expect("null removes dns");
        assert!(clash.0.get("dns").is_none());
    }

    #[test]
    fn ensure_dns_fake_ip_overrides_redir_host_and_keeps_nameservers() {
        let paths = Paths::at("/tmp/app");
        let mut clash = IClashTemp::template(&paths);
        let patch = IClashTemp::patch_from_json(
            r#"{"dns": {"enable": false, "enhanced-mode": "redir-host", "nameserver": ["1.1.1.1"]}}"#,
        )
        .expect("valid JSON");
        clash.patch_config(&patch).expect("accepted");
        clash.ensure_dns_fake_ip();
        let dns = clash
            .0
            .get("dns")
            .and_then(Value::as_mapping)
            .expect("dns section");
        assert_eq!(dns.get("enable"), Some(&Value::Bool(true)));
        assert_eq!(dns.get("enhanced-mode"), Some(&Value::from("fake-ip")));
        assert_eq!(
            dns.get("fake-ip-range"),
            Some(&Value::from("198.18.0.1/16"))
        );
        assert_eq!(
            dns.get("nameserver"),
            Some(&Value::Sequence(vec!["1.1.1.1".into()]))
        );
    }

    #[test]
    fn a_patch_that_is_not_a_json_object_is_refused() {
        assert!(IClashTemp::patch_from_json("{").is_err());
        assert!(IClashTemp::patch_from_json("[]").is_err());
    }

    #[test]
    fn tun_defaults_are_added_on_enable_and_preserve_hand_edited_fields() {
        let paths = Paths::at("/tmp/app");
        let mut clash = IClashTemp::template(&paths);
        clash.remove_tun();
        assert!(clash.0.get("tun").is_none());

        clash.ensure_tun_defaults();
        let tun = clash
            .0
            .get("tun")
            .and_then(Value::as_mapping)
            .expect("tun section");
        assert_eq!(tun.get("enable"), Some(&Value::Bool(false)));
        assert_eq!(tun.get("stack"), Some(&Value::from("mips")));
        assert_eq!(tun.get("auto-route"), Some(&Value::Bool(true)));
        assert_eq!(tun.get("strict-route"), Some(&Value::Bool(false)));
        assert_eq!(tun.get("auto-detect-interface"), Some(&Value::Bool(true)));
        assert_eq!(
            tun.get("dns-hijack"),
            Some(&Value::Sequence(vec![Value::from("any:53")]))
        );

        // A hand-edited advanced field stays when the switch is toggled again.
        let mut edited = Mapping::new();
        edited.insert("stack".into(), "gvisor".into());
        clash.0.insert("tun".into(), edited.into());
        clash.ensure_tun_defaults();
        let tun = clash
            .0
            .get("tun")
            .and_then(Value::as_mapping)
            .expect("tun section");
        assert_eq!(tun.get("stack"), Some(&Value::from("gvisor")));
        assert_eq!(tun.get("auto-route"), Some(&Value::Bool(true)));

        clash.remove_tun();
        assert!(clash.0.get("tun").is_none());
    }

    #[test]
    fn tun_advanced_patch_validates_bounds_and_merges_into_the_section() {
        let paths = Paths::at("/tmp/app");
        let mut clash = IClashTemp::template(&paths);
        clash.ensure_tun_defaults();
        let valid = IClashTemp::patch_from_json(
            r#"{"tun":{"stack":"mixed","device":"utun9","auto-route":false,"auto-detect-interface":false,"dns-hijack":["any:53","8.8.8.8:53"],"strict-route":true,"mtu":1400}}"#,
        )
        .expect("valid JSON");
        clash.patch_config(&valid).expect("valid advanced fields");
        let tun = clash
            .0
            .get("tun")
            .and_then(Value::as_mapping)
            .expect("tun section");
        assert_eq!(tun.get("enable"), Some(&Value::Bool(false)));
        assert_eq!(tun.get("stack"), Some(&Value::from("mixed")));
        assert_eq!(tun.get("device"), Some(&Value::from("utun9")));
        assert_eq!(tun.get("auto-route"), Some(&Value::Bool(false)));
        assert_eq!(tun.get("auto-detect-interface"), Some(&Value::Bool(false)));
        assert_eq!(tun.get("strict-route"), Some(&Value::Bool(true)));
        assert_eq!(tun.get("mtu"), Some(&Value::from(1400u64)));
        assert_eq!(
            tun.get("dns-hijack"),
            Some(&Value::Sequence(vec!["any:53".into(), "8.8.8.8:53".into()]))
        );

        for bad in [
            r#"{"tun":{"stack":"mips"}}"#,
            r#"{"tun":{"device":""}}"#,
            r#"{"tun":{"device":"too-long-device-name"}}"#,
            r#"{"tun":{"device":"bad name"}}"#,
            r#"{"tun":{"auto-route":"yes"}}"#,
            r#"{"tun":{"auto-detect-interface":1}}"#,
            r#"{"tun":{"strict-route":null}}"#,
            r#"{"tun":{"dns-hijack":["any:53",""]}}"#,
            r#"{"tun":{"dns-hijack":"any:53"}}"#,
            r#"{"tun":{"mtu":575}}"#,
            r#"{"tun":{"mtu":65536}}"#,
            r#"{"tun":{"mtu":"1500"}}"#,
            r#"{"tun":{"enable":true}}"#,
        ] {
            let patch = IClashTemp::patch_from_json(bad).expect("JSON");
            assert!(clash.patch_config(&patch).is_err(), "{bad} must be refused");
        }
        assert_eq!(clash.0.get("tun").and_then(Value::as_mapping).unwrap().get("mtu"), Some(&Value::from(1400u64)));
    }

    #[test]
    fn restart_and_reload_keys_are_classified_like_upstream() {
        let effect = |json: &str| {
            let patch = IClashTemp::patch_from_json(json).expect("a patch");
            CoreEffect::for_patch(&patch)
        };
        assert_eq!(effect(r#"{"log-level":"debug"}"#), CoreEffect::Reload);
        assert_eq!(effect(r#"{"allow-lan":true}"#), CoreEffect::Reload);
        assert_eq!(effect(r#"{"ipv6":false}"#), CoreEffect::Reload);
        assert_eq!(effect(r#"{"unified-delay":false}"#), CoreEffect::Reload);
        assert_eq!(effect(r#"{"mixed-port":7890}"#), CoreEffect::Restart);
        assert_eq!(effect(r#"{"socks-port":7898}"#), CoreEffect::Restart);
        assert_eq!(effect(r#"{"port":7899}"#), CoreEffect::Restart);
        assert_eq!(
            effect(r#"{"external-controller":"127.0.0.1:9099"}"#),
            CoreEffect::Restart
        );
        assert_eq!(effect(r#"{"secret":"x"}"#), CoreEffect::Restart);
        assert_eq!(
            effect(r#"{"log-level":"debug","mixed-port":7890}"#),
            CoreEffect::Restart,
            "a restart key wins over a reload key"
        );
        assert_eq!(effect("{}"), CoreEffect::Reload);
    }
}
