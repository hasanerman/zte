mod auth;
mod crypto;
mod discovery;
mod fields;
mod http;
mod masking;
mod router;
mod tls;

use std::io::Write;
use std::process::ExitCode;
use std::time::Duration;

const USAGE: &str = "kullanım: zte kesif [--giris] [--host 192.168.1.1]";
const REPORT: &str = "discovery-report.json";

fn prompt(text: &str) -> Result<(), String> {
    print!("{text}");
    std::io::stdout().flush().map_err(|e| e.to_string())
}

fn run() -> Result<bool, String> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("kesif") {
        return Err(USAGE.into());
    }
    let mut host = "192.168.1.1".to_string();
    let mut with_login = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--giris" => with_login = true,
            "--host" => host = args.next().ok_or(USAGE)?,
            _ => return Err(USAGE.into()),
        }
    }

    let mut router = router::Router::new(http::Https::new(&host)?, Duration::from_millis(500));
    let mut report = discovery::before_login(&mut router);
    report["certificate_sha256"] = router.transport.fingerprint.clone().into();

    let mut ok = true;
    if with_login {
        println!("\nönce modemin kendi arayüzünden çıkış yap");
        prompt("kullanıcı adı: ")?;
        let mut user = String::new();
        std::io::stdin().read_line(&mut user).map_err(|e| e.to_string())?;
        prompt("şifre (görünmez): ")?;
        let password = rpassword::read_password().map_err(|e| e.to_string())?;
        ok = discovery::with_login(&mut router, &mut report, user.trim(), &password);
    }

    let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    std::fs::write(REPORT, text + "\n").map_err(|e| e.to_string())?;
    println!("\nrapor: {REPORT}");
    Ok(ok)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(2),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
