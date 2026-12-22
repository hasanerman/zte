use std::thread;

pub fn show(text: &str) -> Result<(), String> {
    notify_rust::Notification::new()
        .appname("Superbox")
        .summary("Superbox")
        .body(text)
        .show()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn send(text: String) {
    thread::spawn(move || {
        if let Err(error) = show(&text) {
            eprintln!("could not show the notification: {error}");
        }
    });
}
