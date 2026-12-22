# zte

ZTE MF297D (Turkcell Superbox) için yerel panel. Sunucusu da arayüzü de Rust.

Sinyal, bantlar, baz istasyonu, aylık kota, ping, bağlı cihazlar, olay kaydı ve 7 güne kadar grafik. Şimdilik yalnızca okur, modemde ayar değiştirmez.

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
| `--kota 1000` | aylık kota, GB |
| `--ping 1.1.1.1:443` | ping hedefi |
| `--ping-yok` | ping ölçmez, internete hiç çıkmaz |
| `--veri zte.sqlite3` | geçmiş dosyası |
| `--yeni-sertifika` | modem sertifikası değiştiyse |

## bilmen gerekenler

- Panel yalnızca bu bilgisayardan açılır.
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
