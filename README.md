# zte

ZTE MF297D (Turkcell Superbox) için yerel panel. Sunucusu da arayüzü de Rust.

- **Genel**: sinyal, bantlar, baz istasyonu, kota, ping
- **Yer bul**: büyük canlı değer, sesli bildirim, 60 saniyelik konum ölçümü, harici anten karşılaştırması
- **Hız**: elle ya da otomatik hız testi, yük altında gecikme, saatlere göre ping, kayıp ve SINR
- **Geçmiş**: 7 güne kadar grafik, olay kaydı, CSV
- **Cihazlar**: bağlı cihazlar, isim verme
- **SMS**: gelen mesajlar, yalnızca okur
- **Modem**: şebeke modu, bant seçimi, Wi-Fi adı ve şifresi, yeniden başlatma
- **Ayarlar**: kota, bildirim, tanılama raporu

Modem sayfası dışında hiçbir şey modeme yazmaz. O sayfadaki komutlar **gerçek modemde henüz denenmedi**, ilk denemeyi modemin yanındayken yap.

Her değişiklikte eski ve yeni değer gösterilir, onay istenir. 3 dakika içinde "Kalsın" demezsen eski ayar geri yazılır.

## kurulum

[Rust](https://rustup.rs) gerekli, doğru sürümü kendisi indirir. Ubuntu'da ayrıca:

```
sudo apt install build-essential pkg-config libssl-dev
```

## çalıştırma

```
cargo run --release
```

Sonra http://127.0.0.1:8297 adresini aç ve modem şifresini sayfaya yaz. İlk derleme birkaç dakika sürebilir.

Modem olmadan, örnek veriyle:

```
cargo run --release -- --demo
```

| seçenek | ne yapar |
|---|---|
| `--host 192.168.1.1` | modem adresi |
| `--port 8297` | panelin portu |
| `--kota 1000` | aylık kota, GB, Ayarlar sayfasından da değişir |
| `--ag` | aynı ağdaki telefondan da açılır, ilk seferde şifre belirletir |
| `--ag-sifresi` | telefon şifresini değiştirir |
| `--ping 1.1.1.1:443` | ping hedefi |
| `--ping-yok` | ping ölçmez |
| `--veri zte.sqlite3` | geçmiş dosyası |
| `--yeni-sertifika` | modem sertifikası değiştiyse |

## bilmen gerekenler

- Panel yalnızca bu bilgisayardan açılır, `--ag` verirsen ev ağından şifreyle de açılır. Bu bağlantı şifrelenmez. Modem şifresi, SMS ve modem ayarları telefondan açılmaz. Windows güvenlik duvarı izin isteyebilir.
- Hız testi Cloudflare'in `speed.cloudflare.com` sunucusunu kullanır ve en çok yaklaşık 260 MB harcar. Otomatik test kapalı gelir.
- Şifre sadece program açıkken bellekte durur. Yanlışsa tekrar denenmez.
- Modem aynı anda tek oturum tutuyor olabilir. Kendi arayüzüne girersen panel geri çekilir ve en geç 5 dakika sonra yeniden bağlanır.
- Ping, hedefe TCP bağlantı süresidir. ICMP ping'den biraz farklı çıkabilir.
- Geçmiş `zte.sqlite3` dosyasında 90 gün saklanır. İçinde cihaz adları ve MAC adresleri var, paylaşma.

## keşif

```
cargo run --release -- kesif
cargo run --release -- kesif --giris
```

İlki giriş yapmaz. İkincisi şifreyi terminalde sorar, tek deneme yapar, okur ve çıkış yapar. Sonuç `discovery-report.json` dosyasına yazılır, kişisel değerler maskelenir.

## test

```
cargo test -p zte -p shared
```

## durum

Windows ve Ubuntu'da derlendi, testleri geçti. macOS'ta denenmedi. Neyin doğrulandığı [yetenek haritasında](docs/yetenekler.md).
