mod access;
mod auth;
mod change;
mod crypto;
mod demo;
mod discovery;
mod fields;
mod http;
mod masking;
mod monitor;
mod notify;
mod parse;
mod ping;
mod report;
mod router;
mod speed;
mod store;
mod tls;
mod web;

use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use shared::Snapshot;
use tokio::net::TcpListener;
use tokio::sync::watch;

use crate::access::Access;
use crate::http::{Https, Transport};
use crate::monitor::{Command, Monitor};
use crate::router::Router;
use crate::store::Store;

const USAGE: &str = "usage: zte [options]
       zte discover [--login] [--host 192.168.1.1]

  --demo               open with sample data, no router needed
  --host 192.168.1.1   router address
  --port 8297          port of the panel
  --lan                also open it to your phone, asks for a password
  --lan-password       change the phone password
  --quota 1000         monthly quota, GB
  --ping 1.1.1.1:443   ping target
  --no-ping            do not measure ping
  --data zte.sqlite3   history file
  --new-certificate    if the router certificate changed";
const REPORT: &str = "discovery-report.json";

struct Options {
    discover: bool,
    login: bool,
    demo: bool,
    host: String,
    port: u16,
    quota: Option<u32>,
    lan: bool,
    new_password: bool,
    ping: Option<SocketAddr>,
    data: PathBuf,
    new_certificate: bool,
}

fn options(args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        discover: false,
        login: false,
        demo: false,
        host: "192.168.1.1".into(),
        port: 8297,
        quota: None,
        lan: false,
        new_password: false,
        ping: Some(SocketAddr::from((Ipv4Addr::new(1, 1, 1, 1), 443))),
        data: "zte.sqlite3".into(),
        new_certificate: false,
    };
    let mut args = args.peekable();
    if args.next_if_eq("discover").is_some() {
        options.discover = true;
    }
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value\n\n{USAGE}"));
        let wrong = format!("bad value for {arg}\n\n{USAGE}");
        match arg.as_str() {
            "--login" => options.login = true,
            "--demo" => options.demo = true,
            "--host" => options.host = value()?,
            "--port" => options.port = value()?.parse().map_err(|_| wrong)?,
            "--quota" => options.quota = Some(value()?.parse().ok().filter(|gb| *gb > 0).ok_or(wrong)?),
            "--ping" => options.ping = Some(value()?.parse().map_err(|_| wrong)?),
            "--lan" => options.lan = true,
            "--lan-password" => (options.lan, options.new_password) = (true, true),
            "--no-ping" => options.ping = None,
            "--data" => options.data = value()?.into(),
            "--new-certificate" => options.new_certificate = true,
            _ => return Err(USAGE.into()),
        }
    }
    Ok(options)
}

fn prompt(text: &str) -> Result<(), String> {
    print!("{text}");
    std::io::stdout().flush().map_err(|e| e.to_string())
}

fn discover(options: &Options) -> Result<bool, String> {
    let mut router = Router::new(Https::new(&options.host, None)?, Duration::from_millis(500));
    let mut report = discovery::before_login(&mut router);
    report["certificate_sha256"] = router.transport.fingerprint().into();

    let mut ok = true;
    if options.login {
        println!("\nfirst sign out of the router's own page");
        prompt("user name: ")?;
        let mut user = String::new();
        std::io::stdin().read_line(&mut user).map_err(|e| e.to_string())?;
        prompt("password (hidden): ")?;
        let password = rpassword::read_password().map_err(|e| e.to_string())?;
        ok = discovery::with_login(&mut router, &mut report, user.trim(), &password);
    }

    let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    std::fs::write(REPORT, text + "\n").map_err(|e| e.to_string())?;
    println!("\nreport: {REPORT}");
    Ok(ok)
}

fn start<T: Transport + Send + 'static>(
    transport: T,
    store: &Arc<Store>,
    live: &watch::Sender<Snapshot>,
) -> (mpsc::Sender<Command>, thread::JoinHandle<()>) {
    let (sender, receiver) = mpsc::channel();
    let monitor = Monitor::new(
        Router::new(transport, Duration::ZERO),
        store.clone(),
        live.clone(),
    );
    (sender, thread::spawn(move || monitor.run(receiver)))
}

fn new_password() -> Result<String, String> {
    println!("panel password for your phone, make it different from the router password");
    prompt("new password (hidden): ")?;
    let password = rpassword::read_password().map_err(|e| e.to_string())?;
    if password.chars().count() < access::MIN_PASSWORD {
        return Err(format!(
            "the password needs at least {} characters",
            access::MIN_PASSWORD
        ));
    }
    prompt("again: ")?;
    if rpassword::read_password().map_err(|e| e.to_string())? != password {
        return Err("the passwords do not match".into());
    }
    access::hash(&password)
}

// sends nothing, only asks which interface it would use
fn own_address(router: &str) -> Option<String> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((router, 443)).ok()?;
    Some(socket.local_addr().ok()?.ip().to_string())
}

fn panel(options: Options) -> Result<bool, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let interface = if options.lan {
        Ipv4Addr::UNSPECIFIED
    } else {
        Ipv4Addr::LOCALHOST
    };
    let address = SocketAddr::from((interface, options.port));
    let listener = runtime
        .block_on(TcpListener::bind(address))
        .map_err(|e| format!("could not open {address}, the panel may already be running: {e}"))?;

    let store = Arc::new(if options.demo {
        Store::memory()?
    } else {
        Store::open(&options.data)?
    });
    let mut password = None;
    if options.lan {
        password = store.meta("panel_password")?;
        if password.is_none() || options.new_password {
            password = Some(new_password()?);
            store.set_meta("panel_password", password.as_deref())?;
        }
    }
    let mut settings = store.settings()?;
    if let Some(quota) = options.quota {
        settings.quota_gb = quota;
        store.save_settings(&settings)?;
    }
    let own = own_address(&options.host).filter(|_| options.lan);
    let live = watch::Sender::new(Snapshot {
        demo: options.demo,
        settings,
        ping_target: options.ping.map(|target| target.ip().to_string()),
        lan: own.map(|ip| format!("http://{ip}:{}", options.port)),
        ..Default::default()
    });

    let (commands, worker) = if options.demo {
        let demo = demo::Demo::new();
        demo.fill(&store)?;
        let started = start(demo, &store, &live);
        let login = Command::Login {
            user: "demo".into(),
            password: "demo".into(),
        };
        started.0.send(login).map_err(|e| e.to_string())?;
        for tick in 0..60 {
            ping::push(&live, demo::Demo::ping(tick));
        }
        started
    } else {
        if options.new_certificate {
            store.set_meta("certificate", None)?;
        }
        start(
            Https::new(&options.host, store.meta("certificate")?)?,
            &store,
            &live,
        )
    };

    if let Some(target) = options.ping {
        let (live, store) = (live.clone(), store.clone());
        if options.demo {
            thread::spawn(move || {
                for tick in 60..i64::MAX {
                    thread::sleep(Duration::from_secs(5));
                    ping::push(&live, demo::Demo::ping(tick));
                }
            });
        } else {
            thread::spawn(move || ping::run(target, live, store));
        }
    }
    let (tests, requests) = mpsc::channel();
    {
        let (live, store) = (live.clone(), store.clone());
        thread::spawn(move || speed::run(requests, live, store));
    }

    println!(
        "panel: http://127.0.0.1:{}{}",
        options.port,
        if options.demo { " (demo)" } else { "" }
    );
    if let Some(lan) = &live.borrow().lan {
        println!("phone: {lan}");
    }
    println!("Ctrl+C to stop");
    let access = Arc::new(Access::new(options.port, password));
    let app = web::App {
        live,
        commands: commands.clone(),
        tests,
        store,
        access,
    };
    let service = web::routes(app).into_make_service_with_connect_info::<SocketAddr>();
    let served = runtime.block_on(async {
        tokio::select! {
            result = axum::serve(listener, service) => result.map_err(|e| e.to_string()),
            _ = tokio::signal::ctrl_c() => Ok(()),
        }
    });
    println!("stopping");
    let _ = commands.send(Command::Stop);
    let _ = worker.join();
    served.map(|()| true)
}

fn main() -> ExitCode {
    let result = options(std::env::args().skip(1)).and_then(|options| match options.discover {
        true => discover(&options),
        false => panel(options),
    });
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(2),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options, String> {
        options(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn arguments_are_read() {
        let options = parse(&["--port", "9000", "--quota", "500", "--no-ping"]).unwrap();
        assert_eq!(
            (options.port, options.quota, options.ping),
            (9000, Some(500), None)
        );
        assert!(parse(&["discover", "--login"]).unwrap().discover);
        for wrong in [&["--port"][..], &["--quota", "0"], &["--ping", "x"], &["--nope"]] {
            assert!(parse(wrong).is_err());
        }
    }
}
