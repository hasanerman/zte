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
| anlık hız | `realtime_rx_thrpt`, `realtime_tx_thrpt` | doğrulandı, modemin arayüzü 8 ile çarpıyor, yani bayt/sn |
| kablolu cihazlar | `lan_station_list` | doğrulandı |
| wi-fi cihazları | `station_list` | cevap geliyor, liste boştu. 5 GHz ayrımı `ssid_index` içindeki "5G" yazısından |
| sms sayıları | `sms_capacity_info` | doğrulandı |
| sms içeriği | `sms_data_total` | arayüzde var, panelde kodlandı |
| wi-fi adı ve şifresi | `queryAccessPointInfo` | arayüzde var, panelde kodlandı |
| wi-fi durumu | `wifi_*` | doğrulandı |
| şebeke modu | `net_select` | doğrulandı |
| açık bantlar | `lte_band_lock` | doğrulandı, maske B1 B3 B7 B8 B20 B38 |
| zamanlı yeniden başlatma | `reboot_schedule_*` | doğrulandı |

## yazma

| özellik | komut | durum |
|---|---|---|
| wi-fi ayarları | `setAccessPointInfo` | arayüzde var, panelde kodlandı |
| şebeke modu | `SET_BEARER_PREFERENCE` | arayüzde var, panelde kodlandı |
| yeniden başlatma | `REBOOT_DEVICE` | arayüzde var, panelde kodlandı |
| bant seçimi | `BAND_SELECT` | bilinmiyor, sayfası bulunamadı. Panelde kodlandı, maskenin biçimi (`0x5`) tahmin |
| hücre kilidi | `LTE_LOCK_CELL_SET` | bilinmiyor, sayfası bulunamadı, panelde yok |

Bu komutların hiçbiri gerçek modeme gönderilmedi, yalnızca sahte modemle denendi.

Panel bunların dışında yazma komutu göndermez. Bantlar yalnızca modemin ilk okunan listesinden seçilir. Ayar yazılınca modemden tekrar okunur, 3 dakikada onaylanmazsa ya da internet 90 saniye geri gelmezse eskisi yazılır.

Desteklenmeyen alan da modemden boş dönebiliyor.

## panelde denenenler

Panel 22.12.2026'da gerçek modemle açıldı: giriş, canlı sinyal, bantlar, kota, ping ve kablolu cihaz listesi çalıştı. Hız testi gerçek hatta bir kez yapıldı, Windows bildirimi gönderildi.

## henüz denenmeyenler

- oturum düşünce yeniden bağlanma ve modemin kendi arayüzüyle birlikte kullanım
- bütün yazma komutları ve geri alma
- sms içeriği ve `queryAccessPointInfo` cevabının biçimi
- dolu wi-fi cihaz listesi
- cihaz bağlantı süresi, `connect_time` saniye varsayıldı
- konum ölçümü ve harici anten farkı, yalnızca örnek veriyle
- gerçek telefondan erişim, yalnızca Ubuntu içinde ağdan istekle denendi
- otomatik hız testi, Ubuntu ve macOS bildirimleri
- macOS'un tamamı

## bilinen sınırlar

- wi-fi adı değişince bilgisayar ağdan düşerse panel modeme ulaşamaz, geri alma ancak bağlantı gelince çalışır
- wi-fi adı ya da şifresi denenirken program çökerse eski hali hatırlanmaz, şifre diske yazılmıyor
- 2,4 ve 5 GHz birleşik çalışıyorsa wi-fi ayarı değiştirilmez
- fişten çekilerek modem yeniden başlatma tek başına ayırt edilmiyor, "modeme ulaşılamıyor" diye yazılıyor
- iki anten girişi ayrı ayrı okunamıyor, 2x2 mimo'nun çalıştığı doğrulanamaz
- hız testi sürerken ping değerleri yükselir, saatlik tabloya da girer

## henüz yok

sms gönderme ve silme, misafir ağı, kanal seçimi, zamanlı yeniden başlatma ayarı
