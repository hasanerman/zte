<div align="center">

# zte

**ZTE MF297D (Turkcell Superbox) için yerel panel**

Sinyal, bantlar, kota, ping ve geçmiş. Kendi bilgisayarında çalışır, veri toplamaz.
Sunucusu da arayüzü de Rust.

[Site](https://hasanerman.github.io/zte/) · [Kurulum](#kurulum) · [Seçenekler](#seçenekler) · [Yetenek haritası](docs/yetenekler.md)

<img src="docs/img/demo.gif" width="1000" alt="Panelin demo modunda gezinti: sinyal, hız testi, geçmiş, bant değiştirip geri alma, koyu tema">

<sub>Demo modu, bütün değerler örnek.</sub>

</div>

## ne yapar

| sayfa | içinde ne var |
|---|---|
| **Genel** | RSRP, SINR, birleşen bantlar, baz istasyonu, kota, ping |
| **Yer bul** | uzaktan okunan büyük değerler, sesli bildirim, 60 saniyelik konum ölçümü, harici anten karşılaştırması |
| **Hız** | elle ya da otomatik hız testi, hat doluyken gecikme, saatlere göre ping, kayıp ve SINR |
| **Geçmiş** | 7 güne kadar grafik, kopma, hücre ve bant olayları, CSV |
| **Cihazlar** | bağlı cihazlar, isim verme |
| **SMS** | gelen mesajlar, yalnızca okur |
| **Modem** | şebeke modu, bant seçimi, Wi-Fi, yeniden başlatma |
| **Ayarlar** | kota, bildirimler, tanılama raporu |

Türkçe ve İngilizce, açık ve koyu tema, telefona uyumlu.

<table>
<tr>
<td width="50%"><img src="docs/img/yer.webp" alt="Yer bul sayfası"></td>
<td width="50%"><img src="docs/img/hiz.webp" alt="Hız sayfası"></td>
</tr>
<tr>
<td><img src="docs/img/genel-koyu.webp" alt="Genel sayfası, koyu tema"></td>
<td><img src="docs/img/modem.webp" alt="Modem sayfası"></td>
</tr>
</table>

## kurulum

[Rust](https://rustup.rs) gerekli, doğru sürümü kendisi indirir.

```
git clone https://github.com/hasanerman/zte
cd zte
cargo run --release
```

Sonra http://127.0.0.1:8297 adresini aç ve modem şifresini sayfaya yaz. İlk derleme birkaç dakika sürebilir.

Ubuntu'da önce:

```
sudo apt install build-essential pkg-config libssl-dev
```

Modem olmadan, örnek veriyle:

```
cargo run --release -- --demo
```

## seçenekler

Hepsi `--` işaretinden sonra yazılır, örnek: `cargo run --release -- --kota 500`

| seçenek | ne yapar |
|---|---|
| `--demo` | modem olmadan, örnek veriyle açar |
| `--host 192.168.1.1` | modem adresi |
| `--port 8297` | panelin portu |
| `--kota 1000` | aylık kota, GB, Ayarlar sayfasından da değişir |
| `--ag` | aynı ağdaki telefondan da açılır, ilk seferde şifre belirletir |
| `--ag-sifresi` | telefon şifresini değiştirir |
| `--ping 1.1.1.1:443` | ping hedefi |
| `--ping-yok` | ping ölçmez |
| `--veri zte.sqlite3` | geçmiş dosyası |
| `--yeni-sertifika` | modem sertifikası değiştiyse |

## modem ayarları

> [!WARNING]
> Modem sayfasındaki komutlar **gerçek modemde henüz denenmedi**. İlk denemeyi modemin yanındayken yap.

Bu sayfa dışında hiçbir şey modemde ayar değiştirmez.

- Her değişiklikte eski ve yeni değer gösterilir, onay istenir.
- 3 dakika içinde "Kalsın" demezsen ya da internet 90 saniye geri gelmezse eski ayar geri yazılır.
- Wi-Fi ayarını kabloyla bağlıyken değiştir. Bilgisayar ağdan düşerse geri alma da modeme ulaşamaz.
- Operatörün kapattığı bant açılmaz. IMEI, yazılım ve hücre kilidiyle ilgili bir şey yok.

## gizlilik

- Panel yalnızca bu bilgisayardan açılır. `--ag` verirsen ev ağından şifreyle de açılır, bu bağlantı şifrelenmez.
- Modem şifresi, SMS ve modem ayarları telefondan açılmaz.
- Modem şifresi yalnızca program açıkken bellekte durur. Yanlışsa tekrar denenmez.
- Geçmiş `zte.sqlite3` dosyasında 90 gün saklanır. İçinde cihaz adları ve MAC adresleri var, paylaşma.
- Dışarıya yalnızca ping (`1.1.1.1`) ve başlatırsan hız testi (`speed.cloudflare.com`) gider. Bir test en çok yaklaşık 260 MB harcar, otomatik test kapalı gelir.

## bilmen gerekenler

- Modem aynı anda tek oturum tutuyor olabilir. Kendi arayüzüne girersen panel geri çekilir ve en geç 5 dakika sonra yeniden bağlanır.
- Ping, hedefe TCP bağlantı süresidir. ICMP ping'den biraz farklı çıkabilir.
- `--ag` ile açınca Windows güvenlik duvarı izin isteyebilir.

## durum

| ne | sonuç |
|---|---|
| giriş, sinyal, bantlar, kota, ping, kablolu cihazlar | gerçek modemde çalıştı |
| konum ölçümü, telefondan erişim, otomatik hız testi | yalnızca demo ve testlerle denendi |
| SMS ve modem ayarları | gerçek modemde denenmedi |
| Windows, Ubuntu | derlendi, testleri geçti |
| macOS | denenmedi |

Komut komut ayrıntısı [yetenek haritasında](docs/yetenekler.md).

## geliştirme

| klasör | içinde ne var |
|---|---|
| `src` | sunucu, modem istemcisi, kayıt, ping ve hız testi (axum, SQLite) |
| `ui` | arayüz, WebAssembly'ye derlenir (Leptos) |
| `shared` | ikisinin ortak tipleri |
| `docs` | site ve yetenek haritası |

```
cargo test -p zte -p shared
```

Modemin hangi komutlara cevap verdiğini görmek için:

```
cargo run --release -- kesif
cargo run --release -- kesif --giris
```

İlki giriş yapmaz. İkincisi şifreyi terminalde sorar, tek deneme yapar, okur ve çıkış yapar. Sonuç `discovery-report.json` dosyasına yazılır, kişisel değerler maskelenir.

---

Kişisel proje, ZTE ya da Turkcell ile bağlantısı yok.
