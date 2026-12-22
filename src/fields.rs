pub const SIGNAL: &[&str] = &[
    "network_type",
    "rssi",
    "rscp",
    "ecio",
    "lte_rsrp",
    "sinr",
    "cell_id",
    "Z_PCI",
    "Z_dl_earfcn",
    "ZCELLINFO_band",
    "wan_active_band",
    "wan_lte_ca",
    "lte_ca_pcell_band",
    "lte_ca_pcell_bandwidth",
    "lte_ca_pcell_arfcn",
    "lte_ca_scell_band",
    "lte_ca_scell_bandwidth",
    "lte_ca_scell_arfcn",
    "lte_ca_scell_info",
    "lte_multi_ca_scell_info",
];
pub const EXTRA_SIGNAL: &[&str] = &[
    "lte_rsrq",
    "lte_rssi",
    "lte_snr",
    "lte_ca_pcell_freq",
    "lte_ca_scell_freq",
];
pub const STATUS: &[&str] = &[
    "modem_main_state",
    "ppp_status",
    "signalbar",
    "network_provider_fullname",
    "opms_wan_mode",
    "opms_wan_auto_mode",
    "loginfo",
];
pub const LOGIN_STATE: &[&str] = &["psw_fail_num_str", "login_lock_time"];
pub const VERSIONS: &[&str] = &["Language", "cr_version", "wa_inner_version"];
pub const USAGE: &[&str] = &[
    "monthly_tx_bytes",
    "monthly_rx_bytes",
    "monthly_time",
    "data_volume_limit_switch",
    "data_volume_limit_unit",
    "data_volume_limit_size",
    "data_volume_alert_percent",
    "wan_auto_clear_flow_data_switch",
    "traffic_clear_date",
    "flux_limited_disconnect",
];
pub const EXTRA_USAGE: &[&str] = &[
    "realtime_tx_bytes",
    "realtime_rx_bytes",
    "realtime_time",
    "realtime_tx_thrpt",
    "realtime_rx_thrpt",
];
pub const NETWORK_MODE: &[&str] = &[
    "current_network_mode",
    "net_select_mode",
    "net_select",
    "m_netselect_save",
];
pub const BAND_LOCK: &[&str] = &["lte_band_lock", "lte_freq_lock", "lte_ulca_disable"];
pub const WIFI: &[&str] = &[
    "wifi_onoff_state",
    "guest_switch",
    "wifi_chip1_ssid1_switch_onoff",
    "wifi_chip2_ssid1_switch_onoff",
    "wifi_chip1_ssid1_ssid",
    "wifi_chip2_ssid1_ssid",
    "wifi_chip1_ssid1_auth_mode",
    "wifi_chip2_ssid1_auth_mode",
    "wifi_chip1_ssid1_access_sta_num",
    "wifi_chip2_ssid1_access_sta_num",
];
pub const RESTART: &[&str] = &["reboot_schedule_enable", "reboot_schedule_mode"];
pub const STRUCTURES: &[&str] = &["station_list", "lan_station_list", "sms_capacity_info"];
pub const BEFORE_LOGIN: &[(&str, &[&str])] = &[
    ("login_state", LOGIN_STATE),
    ("versions", VERSIONS),
    ("status", STATUS),
    ("signal", SIGNAL),
    ("signal_extra", EXTRA_SIGNAL),
];
pub const AFTER_LOGIN: &[(&str, &[&str])] = &[
    ("login_state", LOGIN_STATE),
    ("versions", VERSIONS),
    ("status", STATUS),
    ("signal", SIGNAL),
    ("signal_extra", EXTRA_SIGNAL),
    ("usage", USAGE),
    ("usage_extra", EXTRA_USAGE),
    ("network_mode", NETWORK_MODE),
    ("band_lock", BAND_LOCK),
    ("wifi", WIFI),
    ("restart", RESTART),
];

pub const LIVE: &[&str] = &[
    "cr_version",
    "loginfo",
    "network_type",
    "network_provider_fullname",
    "ppp_status",
    "lte_rsrp",
    "sinr",
    "cell_id",
    "Z_PCI",
    "Z_dl_earfcn",
    "ZCELLINFO_band",
    "lte_ca_pcell_band",
    "lte_ca_pcell_bandwidth",
    "lte_ca_scell_info",
    "lte_band_lock",
    "monthly_rx_bytes",
    "monthly_tx_bytes",
    "realtime_rx_thrpt",
    "realtime_tx_thrpt",
    "realtime_time",
    "traffic_clear_date",
    "wan_auto_clear_flow_data_switch",
];

// these give away the location or the network
const PRIVATE: &[&str] = &["cell_id", "wifi_chip1_ssid1_ssid", "wifi_chip2_ssid1_ssid"];

pub fn is_shareable(name: &str) -> bool {
    !PRIVATE.contains(&name) && AFTER_LOGIN.iter().any(|(_, names)| names.contains(&name))
}
