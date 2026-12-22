# yetenek haritası

Modem: MF297D, `CR_TKCTURMF297DV1.0.0B18`. Son güncelleme: 22.12.2026

- **doğrulandı**: modemden gerçek cevap alındı
- **arayüzde var**: komut modemin kendi web arayüzünde geçiyor, henüz denenmedi
- **bilinmiyor**: destek ya da anlam belli değil
- **boş**: soruldu, modem boş döndü, gösterilmeyecek

## girişsiz okunanlar

| özellik | komut | durum |
|---|---|---|
| sürüm bilgisi | `cr_version`, `wa_inner_version` | doğrulandı |
| kalan giriş hakkı | `psw_fail_num_str`, `login_lock_time` | doğrulandı |
| şebeke tipi, sinyal çubuğu | `network_type`, `signalbar` | doğrulandı |
| bağlantı durumu | `ppp_status`, `modem_main_state` | doğrulandı |

## girişle okunanlar

| özellik | komut | durum |
|---|---|---|
| giriş, çıkış | `LOGIN_MULTI_USER`, `LOGOUT` | doğrulandı |
| rsrp, sinr | `lte_rsrp`, `sinr` | doğrulandı |
| pci, hücre, earfcn | `Z_PCI`, `cell_id` (hex), `Z_dl_earfcn` | doğrulandı |
| ana bant ve genişliği | `lte_ca_pcell_band`, `lte_ca_pcell_bandwidth` | doğrulandı |
| ek bantlar | `lte_ca_scell_info` | doğrulandı, 2. alanın anlamı bilinmiyor |
| ca durumu | `wan_lte_ca` | doğrulandı |
| rssi | `rssi` | bilinmiyor, işaretsiz geliyor (51), -51 dBm olabilir |
| rsrq | `lte_rsrq` | boş |
| aylık kullanım | `monthly_rx_bytes`, `monthly_tx_bytes`, `monthly_time` | doğrulandı |
| kota ayarı | `data_volume_*`, `traffic_clear_date` | doğrulandı |
| oturum kullanımı | `realtime_rx_bytes`, `realtime_tx_bytes`, `realtime_time` | doğrulandı |
| anlık hız | `realtime_rx_thrpt`, `realtime_tx_thrpt` | değer geliyor, birimi bilinmiyor |
| kablolu cihazlar | `lan_station_list` | doğrulandı |
| wi-fi cihazları | `station_list` | cevap geliyor, liste boştu |
| sms sayıları | `sms_capacity_info` | doğrulandı |
| sms içeriği | `sms_data_total` | arayüzde var |
| wi-fi durumu | `wifi_*` | doğrulandı |
| şebeke modu | `net_select` | doğrulandı |
| açık bantlar | `lte_band_lock` | doğrulandı, maske B1 B3 B7 B8 B20 B38 |
| zamanlı yeniden başlatma | `reboot_schedule_*` | doğrulandı |

## yazma

| özellik | komut | durum |
|---|---|---|
| wi-fi ayarları | `setAccessPointInfo` | arayüzde var |
| şebeke modu | `SET_BEARER_PREFERENCE` | arayüzde var |
| yeniden başlatma | `REBOOT_DEVICE` | arayüzde var |
| bant seçimi | `BAND_SELECT` | bilinmiyor, sayfası bulunamadı |
| hücre kilidi | `LTE_LOCK_CELL_SET` | bilinmiyor, sayfası bulunamadı |

Desteklenmeyen alan da modemden boş dönebiliyor.
