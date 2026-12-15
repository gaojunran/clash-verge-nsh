//! The proxy chain (`proxy-chain*.tsx` upstream): an ordered list of config
//! proxies becomes `dialer-proxy` links in the runtime config's `proxies`.
//! Entry A, exit C is `C.dialer-proxy = B` and `B.dialer-proxy = A`, so choosing
//! C in a group routes traffic through B and then A, as mihomo expects.

use std::collections::HashSet;

use serde_yaml_ng::{Mapping, Value};

/// Rewrites every `dialer-proxy` in `config`'s `proxies` from `chain`: the old
/// links are removed first, then each node after the first dials through its
/// predecessor. With `strict`, names missing from or repeated in `proxies` are
/// rejected so the dialog can report why a chain cannot connect; a render that
/// merely restores an already-active chain is lenient so a profile change can
/// still render.
pub(crate) fn apply(config: &mut Mapping, chain: &[String], strict: bool) -> Result<(), String> {
    clear_dialer_proxies(config);
    if chain.is_empty() {
        return Ok(());
    }

    if strict {
        let mut seen = HashSet::new();
        for name in chain {
            if name.is_empty() {
                return Err("a proxy chain node needs a name".into());
            }
            if !seen.insert(name.as_str()) {
                return Err(format!("proxy chain node \"{name}\" is listed twice"));
            }
        }
        let Some(proxies) = config.get("proxies").and_then(Value::as_sequence) else {
            return Err("the profile has no proxies to chain".into());
        };
        let defined: HashSet<&str> = proxies
            .iter()
            .filter_map(|proxy| proxy.get("name").and_then(Value::as_str))
            .collect();
        for name in chain {
            if !defined.contains(name.as_str()) {
                return Err(format!(
                    "proxy chain node \"{name}\" is not defined in the profile's proxies"
                ));
            }
        }
    }

    let Some(Value::Sequence(proxies)) = config.get_mut("proxies") else {
        return Ok(());
    };
    for (index, name) in chain.iter().enumerate().skip(1) {
        let previous = chain[index - 1].clone();
        if let Some(proxy) = proxies.iter_mut().find_map(|proxy| {
            proxy
                .as_mapping_mut()
                .filter(|map| map.get("name").and_then(Value::as_str) == Some(name.as_str()))
        }) {
            proxy.insert("dialer-proxy".into(), Value::from(previous));
        }
    }
    Ok(())
}

fn clear_dialer_proxies(config: &mut Mapping) {
    let Some(Value::Sequence(proxies)) = config.get_mut("proxies") else {
        return;
    };
    for proxy in proxies {
        if let Some(map) = proxy.as_mapping_mut() {
            map.remove("dialer-proxy");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::apply;
    use serde_yaml_ng::{Mapping, Value};

    fn config() -> Mapping {
        serde_yaml_ng::from_str(
            "proxies:\n\
             \x20 - {name: a, type: http, server: 127.0.0.1, port: 1}\n\
             \x20 - {name: b, type: http, server: 127.0.0.1, port: 2, dialer-proxy: a}\n\
             \x20 - {name: c, type: http, server: 127.0.0.1, port: 3}\n",
        )
        .expect("a config")
    }

    fn dialer(config: &Mapping, name: &str) -> Option<String> {
        config
            .get("proxies")
            .and_then(Value::as_sequence)
            .and_then(|proxies| {
                proxies.iter().find_map(|proxy| {
                    let map = proxy.as_mapping()?;
                    if map.get("name").and_then(Value::as_str) != Some(name) {
                        return None;
                    }
                    Some(
                        map.get("dialer-proxy")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                    )
                })
            })
            .flatten()
    }

    #[test]
    fn a_chain_links_each_node_through_its_predecessor_and_clearing_removes_all_links() {
        let mut config = config();
        apply(&mut config, &["a".into(), "b".into(), "c".into()], true).expect("a chain");
        assert_eq!(dialer(&config, "a"), None);
        assert_eq!(dialer(&config, "b").as_deref(), Some("a"));
        assert_eq!(dialer(&config, "c").as_deref(), Some("b"));

        apply(&mut config, &[], true).expect("clear");
        assert_eq!(
            dialer(&config, "b"),
            None,
            "the old profile link is cleared too"
        );
    }

    #[test]
    fn a_node_missing_from_the_profile_is_refused_only_when_strict() {
        let mut config = config();
        let error = apply(&mut config, &["a".into(), "provider-node".into()], true)
            .expect_err("not a config proxy");
        assert!(error.contains("provider-node"), "{error}");

        apply(&mut config, &["a".into(), "provider-node".into()], false)
            .expect("a render tolerates a vanished node");
        assert_eq!(dialer(&config, "b"), None);
    }
}
