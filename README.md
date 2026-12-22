<div align="center">

# zte

**A local panel for the ZTE MF297D (Turkcell Superbox)**

Signal, bands, quota, ping and history. Runs on your own computer, collects nothing.
Server and UI are both written in Rust.

[Website](https://hasanerman.github.io/zte/) · [Install](#install) · [Options](#options) · [Capability map](docs/capabilities.md)

<img src="docs/img/demo.gif" width="1000" alt="A tour of the panel in demo mode: signal, speed test, history, changing bands and reverting, dark theme">

<sub>Demo mode, every value is made up.</sub>

</div>

## what it does

| page | what is in it |
|---|---|
| **Overview** | RSRP, SINR, combined bands, cell, quota, ping |
| **Find spot** | big values you can read from across the room, sound, 60 second spot measurements, external antenna comparison |
| **Speed** | manual or automatic speed test, latency under load, ping, loss and SINR by hour |
| **History** | charts up to 7 days, drops, cell and band changes, CSV |
| **Devices** | connected devices, give them names |
| **SMS** | received messages, read only |
| **Router** | network mode, band selection, Wi-Fi, restart |
| **Settings** | quota, notifications, diagnostic report |

English and Turkish, light and dark theme, works on phones.

<table>
<tr>
<td width="50%"><img src="docs/img/spot.webp" alt="Find spot page"></td>
<td width="50%"><img src="docs/img/speed.webp" alt="Speed page"></td>
</tr>
<tr>
<td><img src="docs/img/overview-dark.webp" alt="Overview page, dark theme"></td>
<td><img src="docs/img/router.webp" alt="Router page"></td>
</tr>
</table>

## install

You need [Rust](https://rustup.rs), it downloads the right version by itself.

```
git clone https://github.com/hasanerman/zte
cd zte
cargo run --release
```

Then open http://127.0.0.1:8297 and type your router password on the page. The first build can take a few minutes.

On Ubuntu, first:

```
sudo apt install build-essential pkg-config libssl-dev
```

Without a router, with sample data:

```
cargo run --release -- --demo
```

## options

They all go after `--`, for example: `cargo run --release -- --quota 500`

| option | what it does |
|---|---|
| `--demo` | opens with sample data, no router needed |
| `--host 192.168.1.1` | router address |
| `--port 8297` | port of the panel |
| `--quota 1000` | monthly quota in GB, can also be changed on the Settings page |
| `--lan` | also opens it to phones on the same network, asks you to set a password the first time |
| `--lan-password` | changes the phone password |
| `--ping 1.1.1.1:443` | ping target |
| `--no-ping` | does not measure ping |
| `--data zte.sqlite3` | history file |
| `--new-certificate` | if the router certificate changed |

## router settings

> [!WARNING]
> The commands on the Router page have **not been tried on a real router yet**. Be next to the router the first time.

Nothing outside that page changes a router setting.

- Every change shows the old and new value and asks first.
- If you do not press "Keep" within 3 minutes, or the internet is gone for 90 seconds, the old setting is written back.
- Change Wi-Fi settings over a cable. If the computer drops off the network, the revert cannot reach the router either.
- Bands your operator closed stay closed. There is nothing for IMEI, firmware or cell lock.

## privacy

- The panel only opens on this computer. With `--lan` it also opens on your home network with a password, and that connection is not encrypted.
- The router password, SMS and router settings are not available from a phone.
- The router password stays in memory while the program runs. If it is wrong, it is not tried again.
- History is kept for 90 days in `zte.sqlite3`. It holds device names and MAC addresses, so do not share it.
- Only ping (`1.1.1.1`) and the speed test (`speed.cloudflare.com`), if you start one, go out to the internet. A test uses about 260 MB at most, and the automatic test is off by default.

## good to know

- The router may allow only one session at a time. If you open its own page, the panel steps back and reconnects within 5 minutes.
- Ping is the time of a TCP connection to the target. It can differ a little from ICMP ping.
- With `--lan`, the Windows firewall may ask for permission.

## status

| what | result |
|---|---|
| login, signal, bands, quota, ping, wired devices | worked with a real router |
| spot measurement, phone access, automatic speed test | only tried in the demo and tests |
| SMS and router settings | not tried on a real router |
| Windows, Ubuntu | builds, tests pass |
| macOS | not tried |

Command by command details are in the [capability map](docs/capabilities.md).

## development

| folder | what is in it |
|---|---|
| `src` | server, router client, storage, ping and speed test (axum, SQLite) |
| `ui` | interface, compiled to WebAssembly (Leptos) |
| `shared` | types used by both |
| `docs` | website and capability map |

```
cargo test -p zte -p shared
```

To see which commands your router answers:

```
cargo run --release -- discover
cargo run --release -- discover --login
```

The first one does not log in. The second asks for the password in the terminal, tries once, reads and logs out. The result goes to `discovery-report.json` with personal values masked.

---

A personal project, not affiliated with ZTE or Turkcell.
