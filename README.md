# zte

ZTE MF297D (Turkcell Superbox) için yerel panel. Rust ile yazılıyor, şu an keşif aşamasında.

## kurulum

[Rust](https://rustup.rs) 1.88+ gerekli. Ubuntu'da ayrıca:

```
sudo apt install build-essential pkg-config libssl-dev
```

## keşif

```
cargo run --release -- kesif
cargo run --release -- kesif --giris
```

İlki giriş yapmaz. İkincisi şifreyi terminalde sorar, tek deneme yapar, okur ve çıkış yapar. Şifre kaydedilmez.

Sonuç `discovery-report.json` dosyasına yazılır, kişisel değerler maskelenir.

## test

```
cargo test
```

## durum

[yetenek haritası](docs/yetenekler.md)

Windows ve Ubuntu'da denendi, macOS'ta denenmedi.
