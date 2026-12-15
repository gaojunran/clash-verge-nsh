//! `verge.yaml`: the app's own settings (`docs/p2-runtime.md` §1.2).
//!
//! A copy of upstream's `IVerge` (`src-tauri/src/config/verge.rs:16`, 77 fields at
//! rev 56cae8e9), field for field, `template()` values included: the Tauri app and
//! this one then read and write the same file with the same meaning.
//!
//! `webdav_url` / `webdav_username` / `webdav_password` are serialized through
//! `store/encrypt.rs` (AES-GCM under `<home>/.encryption_key`), as upstream's
//! `config/encrypt.rs` does. They are plaintext in memory and for the shell's
//! JSON, and encrypted only while `store/io.rs` reads or writes `verge.yaml`.
//!
//! Per-platform fields upstream hides with `cfg` are all here: they are what a
//! Tauri file written on another platform carries.

use serde::{Deserialize, Serialize};

/// Upstream's `DEFAULT_PAC` (`src-tauri/src/config/mod.rs:31`): the proxy
/// auto-config script, with `%mixed-port%` filled in by the renderer.
pub const DEFAULT_PAC: &str = r#"function FindProxyForURL(url, host) {
  return "PROXY 127.0.0.1:%mixed-port%; SOCKS5 127.0.0.1:%mixed-port%; DIRECT;";
}
"#;

/// ### `verge.yaml` schema
#[derive(Default, Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct IVerge {
    /// silent | error | warn | info | debug | trace
    pub app_log_level: Option<String>,

    /// Maximum app log size in KiB.
    pub app_log_max_size: Option<u64>,

    pub app_log_max_count: Option<usize>,
    pub language: Option<String>,

    /// `light` or `dark` or `system`
    pub theme_mode: Option<String>,
    pub tray_event: Option<String>,
    pub env_type: Option<String>,
    pub start_page: Option<String>,
    pub startup_script: Option<String>,

    pub traffic_graph: Option<bool>,

    /// show memory info (only for Mihomo)
    pub enable_memory_usage: Option<bool>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_group_icon: Option<bool>,

    pub pause_render_traffic_stats_on_blur: Option<bool>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub common_tray_icon: Option<bool>,

    #[cfg(target_os = "macos")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tray_icon: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub menu_icon: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub menu_order: Option<Vec<String>>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy_group_tools_position: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice_position: Option<String>,

    pub collapse_navbar: Option<bool>,

    pub sysproxy_tray_icon: Option<bool>,

    pub tun_tray_icon: Option<bool>,

    pub enable_tun_mode: Option<bool>,

    pub enable_auto_launch: Option<bool>,

    pub enable_silent_start: Option<bool>,

    pub enable_system_proxy: Option<bool>,

    pub enable_proxy_guard: Option<bool>,

    pub enable_bypass_check: Option<bool>,

    /// Initial DNS override preference for profiles without a saved setting.
    pub enable_dns_settings: Option<bool>,

    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub profile_dns_settings: std::collections::BTreeMap<String, ProfileDnsSettings>,

    pub use_default_bypass: Option<bool>,
    pub system_proxy_bypass: Option<String>,

    pub proxy_guard_duration: Option<u64>,

    pub proxy_auto_config: Option<bool>,
    pub pac_file_content: Option<String>,
    pub proxy_host: Option<String>,

    pub theme_setting: Option<IVergeTheme>,
    pub web_ui_list: Option<Vec<String>>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub clash_core: Option<String>,

    /// format: {func},{key}
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hotkeys: Option<Vec<String>>,

    pub enable_global_hotkey: Option<bool>,

    pub home_cards: Option<serde_json::Value>,

    pub auto_close_connection: Option<bool>,

    pub auto_switch_selector_group: Option<bool>,

    pub auto_check_update: Option<bool>,

    /// Minutes between automatic subscription updates; 0 turns the timer off.
    pub profile_auto_update_interval: Option<u64>,

    pub default_latency_test: Option<String>,

    pub default_latency_timeout: Option<i16>,

    pub enable_auto_delay_detection: Option<bool>,

    /// 自动检测当前节点延迟的间隔（分钟）
    pub auto_delay_detection_interval_minutes: Option<u64>,

    pub enable_builtin_enhanced: Option<bool>,

    pub proxy_layout_column: Option<u8>,

    pub test_list: Option<Vec<IVergeTestItem>>,

    /// 0: 不清理; 1: 1天；2: 7天; 3: 30天; 4: 90天
    pub auto_log_clean: Option<i32>,

    pub enable_auto_backup_schedule: Option<bool>,

    /// Automatic backup interval in hours
    pub auto_backup_interval_hours: Option<u64>,

    pub auto_backup_on_change: Option<bool>,

    /// verge 的各种 port 用于覆盖 clash 的各种 port
    #[cfg(not(target_os = "windows"))]
    pub verge_redir_port: Option<u16>,

    #[cfg(not(target_os = "windows"))]
    pub verge_redir_enabled: Option<bool>,

    #[cfg(target_os = "linux")]
    pub verge_tproxy_port: Option<u16>,

    #[cfg(target_os = "linux")]
    pub verge_tproxy_enabled: Option<bool>,

    pub verge_mixed_port: Option<u16>,

    pub verge_socks_port: Option<u16>,

    pub verge_socks_enabled: Option<bool>,

    pub verge_port: Option<u16>,

    pub verge_http_enabled: Option<bool>,

    #[serde(
        serialize_with = "crate::store::encrypt::serialize_encrypted",
        deserialize_with = "crate::store::encrypt::deserialize_encrypted",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub webdav_url: Option<String>,

    #[serde(
        serialize_with = "crate::store::encrypt::serialize_encrypted",
        deserialize_with = "crate::store::encrypt::deserialize_encrypted",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub webdav_username: Option<String>,

    #[serde(
        serialize_with = "crate::store::encrypt::serialize_encrypted",
        deserialize_with = "crate::store::encrypt::deserialize_encrypted",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub webdav_password: Option<String>,

    #[cfg(target_os = "macos")]
    pub enable_tray_speed: Option<bool>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub tray_proxy_groups_display_mode: Option<String>,
    pub tray_inline_outbound_modes: Option<bool>,

    pub enable_auto_light_weight_mode: Option<bool>,

    /// 自动进入轻量模式的延迟（分钟）
    pub auto_light_weight_minutes: Option<u64>,

    pub enable_hover_jump_navigator: Option<bool>,

    /// 代理页面自动滚动延迟（毫秒）
    pub hover_jump_navigator_delay: Option<u64>,

    pub enable_external_controller: Option<bool>,
}

#[derive(Default, Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct IVergeTestItem {
    pub uid: Option<String>,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub url: Option<String>,
}

#[derive(Default, Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct IVergeTheme {
    pub primary_color: Option<String>,
    pub secondary_color: Option<String>,
    pub primary_text: Option<String>,
    pub secondary_text: Option<String>,
    pub info_color: Option<String>,
    pub error_color: Option<String>,
    pub warning_color: Option<String>,
    pub success_color: Option<String>,
    pub font_family: Option<String>,
    pub css_injection: Option<String>,
}

/// One profile's DNS override preference (upstream `config/dns.rs:114`).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ProfileDnsSettings {
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmation: Option<String>,
}

impl IVerge {
    pub fn get_valid_clash_core(&self) -> String {
        self.clash_core
            .clone()
            .unwrap_or_else(|| "verge-mihomo".into())
    }

    pub fn template() -> Self {
        Self {
            app_log_max_size: Some(128),
            app_log_max_count: Some(8),
            clash_core: Some("verge-mihomo".into()),
            language: Some(clash_verge_i18n::system_language().into()),
            theme_mode: Some("system".into()),
            #[cfg(not(target_os = "windows"))]
            env_type: Some("bash".into()),
            #[cfg(target_os = "windows")]
            env_type: Some("powershell".into()),
            start_page: Some("/".into()),
            traffic_graph: Some(true),
            enable_memory_usage: Some(true),
            enable_group_icon: Some(true),
            pause_render_traffic_stats_on_blur: Some(true),
            #[cfg(target_os = "macos")]
            tray_icon: Some("monochrome".into()),
            menu_icon: Some("monochrome".into()),
            notice_position: Some("top-right".into()),
            collapse_navbar: Some(false),
            common_tray_icon: Some(false),
            sysproxy_tray_icon: Some(false),
            tun_tray_icon: Some(false),
            enable_auto_launch: Some(false),
            enable_silent_start: Some(false),
            enable_hover_jump_navigator: Some(true),
            hover_jump_navigator_delay: Some(280),
            enable_system_proxy: Some(false),
            proxy_auto_config: Some(false),
            pac_file_content: Some(DEFAULT_PAC.into()),
            proxy_host: Some("127.0.0.1".into()),
            #[cfg(not(target_os = "windows"))]
            verge_redir_port: Some(7895),
            #[cfg(not(target_os = "windows"))]
            verge_redir_enabled: Some(false),
            #[cfg(target_os = "linux")]
            verge_tproxy_port: Some(7896),
            #[cfg(target_os = "linux")]
            verge_tproxy_enabled: Some(false),
            verge_mixed_port: Some(7897),
            verge_socks_port: Some(7898),
            verge_socks_enabled: Some(false),
            verge_port: Some(7899),
            verge_http_enabled: Some(false),
            enable_proxy_guard: Some(false),
            enable_bypass_check: Some(true),
            use_default_bypass: Some(true),
            proxy_guard_duration: Some(30),
            auto_close_connection: Some(true),
            auto_switch_selector_group: Some(true),
            auto_check_update: Some(true),
            profile_auto_update_interval: Some(0),
            enable_builtin_enhanced: Some(true),
            auto_log_clean: Some(2), // 1: 1天, 2: 7天, 3: 30天, 4: 90天
            enable_auto_backup_schedule: Some(false),
            auto_backup_interval_hours: Some(24),
            auto_backup_on_change: Some(true),
            #[cfg(target_os = "macos")]
            enable_tray_speed: Some(false),
            tray_proxy_groups_display_mode: Some("default".into()),
            tray_inline_outbound_modes: Some(false),
            enable_global_hotkey: Some(true),
            enable_auto_light_weight_mode: Some(false),
            auto_light_weight_minutes: Some(10),
            enable_dns_settings: Some(false),
            home_cards: None,
            enable_external_controller: Some(false),
            ..Self::default()
        }
    }

    /// Overwrites every field `patch` sets, and leaves the rest alone
    /// (`patch_opt_field!`, upstream `config/mod.rs:22`).
    pub fn patch_config(&mut self, patch: &Self) {
        macro_rules! patch_opt_field {
            ($key:ident) => {
                if patch.$key.is_some() {
                    self.$key = patch.$key.clone();
                }
            };
        }

        patch_opt_field!(app_log_level);
        patch_opt_field!(app_log_max_size);
        patch_opt_field!(app_log_max_count);

        patch_opt_field!(language);
        patch_opt_field!(theme_mode);
        patch_opt_field!(tray_event);
        patch_opt_field!(env_type);
        patch_opt_field!(start_page);
        patch_opt_field!(startup_script);
        patch_opt_field!(traffic_graph);
        patch_opt_field!(enable_memory_usage);
        patch_opt_field!(enable_group_icon);
        patch_opt_field!(pause_render_traffic_stats_on_blur);
        #[cfg(target_os = "macos")]
        patch_opt_field!(tray_icon);
        patch_opt_field!(menu_icon);
        patch_opt_field!(menu_order);
        patch_opt_field!(proxy_group_tools_position);
        patch_opt_field!(notice_position);
        patch_opt_field!(collapse_navbar);
        patch_opt_field!(common_tray_icon);
        patch_opt_field!(sysproxy_tray_icon);
        patch_opt_field!(tun_tray_icon);

        patch_opt_field!(enable_tun_mode);
        patch_opt_field!(enable_auto_launch);
        patch_opt_field!(enable_silent_start);
        patch_opt_field!(enable_hover_jump_navigator);
        patch_opt_field!(hover_jump_navigator_delay);
        #[cfg(not(target_os = "windows"))]
        patch_opt_field!(verge_redir_port);
        #[cfg(not(target_os = "windows"))]
        patch_opt_field!(verge_redir_enabled);
        #[cfg(target_os = "linux")]
        patch_opt_field!(verge_tproxy_port);
        #[cfg(target_os = "linux")]
        patch_opt_field!(verge_tproxy_enabled);
        patch_opt_field!(verge_mixed_port);
        patch_opt_field!(verge_socks_port);
        patch_opt_field!(verge_socks_enabled);
        patch_opt_field!(verge_port);
        patch_opt_field!(verge_http_enabled);
        patch_opt_field!(enable_system_proxy);
        patch_opt_field!(enable_proxy_guard);
        patch_opt_field!(enable_bypass_check);
        patch_opt_field!(use_default_bypass);
        patch_opt_field!(system_proxy_bypass);
        patch_opt_field!(proxy_guard_duration);
        patch_opt_field!(proxy_auto_config);
        patch_opt_field!(pac_file_content);
        patch_opt_field!(proxy_host);
        patch_opt_field!(theme_setting);
        patch_opt_field!(web_ui_list);
        patch_opt_field!(clash_core);
        patch_opt_field!(hotkeys);
        patch_opt_field!(enable_global_hotkey);

        patch_opt_field!(auto_close_connection);
        patch_opt_field!(auto_switch_selector_group);
        patch_opt_field!(auto_check_update);
        patch_opt_field!(profile_auto_update_interval);
        patch_opt_field!(default_latency_test);
        patch_opt_field!(default_latency_timeout);
        patch_opt_field!(enable_auto_delay_detection);
        patch_opt_field!(auto_delay_detection_interval_minutes);
        patch_opt_field!(enable_builtin_enhanced);
        patch_opt_field!(proxy_layout_column);
        patch_opt_field!(test_list);
        patch_opt_field!(auto_log_clean);
        patch_opt_field!(enable_auto_backup_schedule);
        patch_opt_field!(auto_backup_interval_hours);
        patch_opt_field!(auto_backup_on_change);

        patch_opt_field!(webdav_url);
        patch_opt_field!(webdav_username);
        patch_opt_field!(webdav_password);

        #[cfg(target_os = "macos")]
        patch_opt_field!(enable_tray_speed);
        patch_opt_field!(tray_proxy_groups_display_mode);
        patch_opt_field!(tray_inline_outbound_modes);
        patch_opt_field!(enable_auto_light_weight_mode);
        patch_opt_field!(auto_light_weight_minutes);
        patch_opt_field!(enable_dns_settings);
        patch_opt_field!(home_cards);
        patch_opt_field!(enable_external_controller);
    }
}

#[cfg(test)]
mod tests {
    use super::IVerge;

    #[test]
    fn a_patch_changes_only_the_fields_it_sets() {
        let mut verge = IVerge::template();
        let patch = IVerge {
            theme_mode: Some("dark".into()),
            ..IVerge::default()
        };

        verge.patch_config(&patch);

        assert_eq!(verge.theme_mode.as_deref(), Some("dark"));
        assert_eq!(verge.start_page.as_deref(), Some("/"));
        assert_eq!(verge.app_log_max_size, Some(128));
    }

    #[test]
    fn silent_start_proxy_guard_and_hotkeys_patch_and_round_trip() {
        let mut verge = IVerge::template();
        assert_eq!(verge.enable_silent_start, Some(false));
        assert_eq!(verge.enable_proxy_guard, Some(false));
        assert_eq!(verge.proxy_guard_duration, Some(30));
        assert_eq!(verge.enable_global_hotkey, Some(true));

        let patch = IVerge {
            enable_silent_start: Some(true),
            enable_proxy_guard: Some(true),
            proxy_guard_duration: Some(15),
            hotkeys: Some(vec!["open_or_close_dashboard,Ctrl+Shift+K".into()]),
            enable_global_hotkey: Some(false),
            ..IVerge::default()
        };
        verge.patch_config(&patch);
        assert_eq!(verge.enable_silent_start, Some(true));
        assert_eq!(verge.enable_proxy_guard, Some(true));
        assert_eq!(verge.proxy_guard_duration, Some(15));
        assert_eq!(
            verge.hotkeys.as_deref(),
            Some(&["open_or_close_dashboard,Ctrl+Shift+K".to_string()][..])
        );
        assert_eq!(verge.enable_global_hotkey, Some(false));

        let text = serde_yaml_ng::to_string(&verge).expect("verge serializes");
        let parsed: IVerge = serde_yaml_ng::from_str(&text).expect("verge parses");
        assert_eq!(parsed.enable_silent_start, Some(true));
        assert_eq!(parsed.proxy_guard_duration, Some(15));
        assert_eq!(
            parsed.hotkeys.as_deref(),
            Some(&["open_or_close_dashboard,Ctrl+Shift+K".to_string()][..])
        );
    }
}
