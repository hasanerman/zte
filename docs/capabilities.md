# capability map

Router: MF297D, `CR_TKCTURMF297DV1.0.0B18`. Last update: 22 Dec 2026

- **verified**: got a real answer from the router
- **in stock UI**: the router's own web page uses this command, not tried yet
- **unknown**: support or meaning is not clear
- **empty**: asked, the router returned nothing, so it is not shown

## read without login

| feature | command | status |
|---|---|---|
| version | `cr_version`, `wa_inner_version` | verified |
| login attempts left | `psw_fail_num_str`, `login_lock_time` | verified |
| network type, signal bars | `network_type`, `signalbar` | verified |
| connection state | `ppp_status`, `modem_main_state` | verified |

## read with login

| feature | command | status |
|---|---|---|
| login, logout | `LOGIN_MULTI_USER`, `LOGOUT` | verified |
| rsrp, sinr | `lte_rsrp`, `sinr` | verified |
| pci, cell, earfcn | `Z_PCI`, `cell_id` (hex), `Z_dl_earfcn` | verified |
| main band and width | `lte_ca_pcell_band`, `lte_ca_pcell_bandwidth` | verified |
| extra bands | `lte_ca_scell_info` | verified, meaning of the 2nd field is unknown |
| ca state | `wan_lte_ca` | verified |
| rssi | `rssi` | unknown, comes without a sign (51), may be -51 dBm |
| rsrq | `lte_rsrq` | empty |
| monthly usage | `monthly_rx_bytes`, `monthly_tx_bytes`, `monthly_time` | verified |
| quota setting | `data_volume_*`, `traffic_clear_date` | verified |
| session usage | `realtime_rx_bytes`, `realtime_tx_bytes`, `realtime_time` | verified |
| current speed | `realtime_rx_thrpt`, `realtime_tx_thrpt` | verified, the stock page multiplies by 8, so bytes/s |
| wired devices | `lan_station_list` | verified |
| wi-fi devices | `station_list` | answers, but the list was empty. 5 GHz is told apart by "5G" inside `ssid_index` |
| sms counts | `sms_capacity_info` | verified |
| sms content | `sms_data_total` | in stock UI, coded in the panel |
| wi-fi name and password | `queryAccessPointInfo` | in stock UI, coded in the panel |
| wi-fi state | `wifi_*` | verified |
| network mode | `net_select` | verified |
| open bands | `lte_band_lock` | verified, the mask is B1 B3 B7 B8 B20 B38 |
| scheduled restart | `reboot_schedule_*` | verified |

## write

| feature | command | status |
|---|---|---|
| wi-fi settings | `setAccessPointInfo` | in stock UI, coded in the panel |
| network mode | `SET_BEARER_PREFERENCE` | in stock UI, coded in the panel |
| restart | `REBOOT_DEVICE` | in stock UI, coded in the panel |
| band selection | `BAND_SELECT` | unknown, no page uses it. Coded in the panel, the mask format (`0x5`) is a guess |
| cell lock | `LTE_LOCK_CELL_SET` | unknown, no page uses it, not in the panel |

None of these were sent to a real router, only to a fake one in the tests.

The panel sends no other write command. Bands can only be picked from the list first read from the router. After a write the setting is read back. If it is not confirmed in 3 minutes, or the internet is gone for 90 seconds, the old one is written again.

An unsupported field can also come back empty.

## tried in the panel

The panel was opened with a real router on 22 Dec 2026: login, live signal, bands, quota, ping and the wired device list worked. The speed test ran once on a real line, and a Windows notification was sent.

## not tried yet

- all write commands and the revert
- the format of sms content and of the `queryAccessPointInfo` answer
- a wi-fi device list with devices in it
- device connection time, `connect_time` is assumed to be seconds
- reconnecting after a lost session, and use next to the router's own page
- spot measurement and the external antenna difference, only with sample data
- access from a real phone, only tried with network requests inside Ubuntu
- automatic speed test, Ubuntu and macOS notifications
- all of macOS

## known limits

- if a new wi-fi name drops the computer off the network, the panel loses the router and can only revert once it is back
- if the program crashes while a wi-fi name or password is being tried, the old one is forgotten, because the password is never written to disk
- wi-fi settings are not changed while 2.4 and 5 GHz are combined
- unplugging the router is not told apart, it is shown as "router unreachable"
- the two antenna ports cannot be read separately, so 2x2 mimo cannot be confirmed
- ping rises during a speed test, and that ends up in the hourly table too

## not there

sending and deleting sms, guest network, channel selection, changing the restart schedule
