use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use shared::{Phase, Session, Snapshot, Speed, TestError, Testing};
use tokio::sync::watch;

use crate::monitor::now;
use crate::ping;
use crate::store::Store;
use crate::tls::{self, Stream};

const HOST: &str = "speed.cloudflare.com";
const STREAMS: usize = 4;
const LENGTH: Duration = Duration::from_secs(8);
// don't measure while tcp speeds up
const WARMUP: Duration = Duration::from_millis(1500);
const TIMEOUT: Duration = Duration::from_secs(5);
const DOWN_LIMIT: u64 = 200_000_000;
const UP_LIMIT: u64 = 60_000_000;
const CHUNK: usize = 25_000_000;
const SETTLE: i64 = 120;

type Result<T> = std::result::Result<T, TestError>;

fn failed(error: impl ToString) -> TestError {
    TestError::Failed(error.to_string())
}

struct Transfer {
    phase: Phase,
    bytes: AtomicU64,
    limit: u64,
    deadline: Instant,
    error: Mutex<Option<TestError>>,
}

impl Transfer {
    fn over(&self) -> bool {
        Instant::now() >= self.deadline || self.bytes.load(Ordering::Relaxed) >= self.limit
    }

    fn count(&self, bytes: usize) {
        self.bytes.fetch_add(bytes as u64, Ordering::Relaxed);
    }

    fn stream(&self, address: SocketAddr) -> Result<()> {
        while !self.over() {
            let tcp = TcpStream::connect_timeout(&address, TIMEOUT).map_err(failed)?;
            tcp.set_read_timeout(Some(TIMEOUT)).map_err(failed)?;
            tcp.set_write_timeout(Some(TIMEOUT)).map_err(failed)?;
            let mut stream = tls::public(HOST, tcp).map_err(failed)?;
            match self.phase {
                Phase::Upload => self.send(&mut *stream)?,
                _ => self.receive(&mut *stream)?,
            }
        }
        Ok(())
    }

    fn receive(&self, stream: &mut dyn Stream) -> Result<()> {
        let request =
            format!("GET /__down?bytes={CHUNK} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).map_err(failed)?;
        self.count(check(stream)?);
        let mut buffer = vec![0; 64 * 1024];
        while !self.over() {
            match stream.read(&mut buffer).map_err(failed)? {
                0 => break,
                read => self.count(read),
            }
        }
        Ok(())
    }

    fn send(&self, stream: &mut dyn Stream) -> Result<()> {
        let request = format!(
            "POST /__up HTTP/1.1\r\nHost: {HOST}\r\nContent-Type: application/octet-stream\r\n\
             Content-Length: {CHUNK}\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).map_err(failed)?;
        let buffer = vec![0; 16 * 1024];
        let mut left = CHUNK;
        while left > 0 && !self.over() {
            let size = left.min(buffer.len());
            stream.write_all(&buffer[..size]).map_err(failed)?;
            self.count(size);
            left -= size;
        }
        if left == 0 {
            check(stream)?;
        }
        Ok(())
    }
}

fn check(stream: &mut dyn Stream) -> Result<usize> {
    let mut head = Vec::new();
    let mut buffer = [0; 4096];
    let end = loop {
        if let Some(end) = head.windows(4).position(|w| w == b"\r\n\r\n") {
            break end + 4;
        }
        match stream.read(&mut buffer).map_err(failed)? {
            0 => return Err(failed("the server reply was cut off")),
            read => head.extend_from_slice(&buffer[..read]),
        }
    };
    status(&head)?;
    Ok(head.len() - end)
}

fn status(head: &[u8]) -> Result<()> {
    match head.split(|b| *b == b' ').nth(1) {
        Some(b"200") => Ok(()),
        Some(b"429") => Err(TestError::Limited),
        Some(code) => Err(failed(format!(
            "the server returned {}",
            String::from_utf8_lossy(code)
        ))),
        None => Err(failed("could not understand the server reply")),
    }
}

fn median(mut values: Vec<f32>) -> Option<f32> {
    values.sort_by(f32::total_cmp);
    values.get(values.len() / 2).copied()
}

fn mbps(bytes: u64, time: Duration) -> f32 {
    (bytes as f64 * 8.0 / 1e6 / time.as_secs_f64().max(0.001)) as f32
}

fn show(live: &watch::Sender<Snapshot>, phase: Phase, mbps: Option<f32>) {
    live.send_modify(|s| s.testing = Some(Testing { phase, mbps }));
}

struct Measured {
    mbps: f32,
    latency: Option<f32>,
    bytes: u64,
}

fn transfer(
    live: &watch::Sender<Snapshot>,
    address: SocketAddr,
    phase: Phase,
    limit: u64,
) -> Result<Measured> {
    show(live, phase, None);
    let started = Instant::now();
    let transfer = Transfer {
        phase,
        bytes: AtomicU64::new(0),
        limit,
        deadline: started + LENGTH,
        error: Mutex::new(None),
    };
    let finished = AtomicBool::new(false);
    let mut marks = vec![(Duration::ZERO, 0)];
    let mut latency = Vec::new();

    thread::scope(|scope| {
        let workers: Vec<_> = (0..STREAMS)
            .map(|_| {
                scope.spawn(|| {
                    if let Err(error) = transfer.stream(address) {
                        transfer
                            .error
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .get_or_insert(error);
                    }
                })
            })
            .collect();
        let pinger = scope.spawn(|| {
            let mut found = Vec::new();
            while !finished.load(Ordering::Relaxed) {
                found.extend(ping::measure(&address));
                thread::sleep(Duration::from_millis(300));
            }
            found
        });
        while !transfer.over() && workers.iter().any(|worker| !worker.is_finished()) {
            thread::sleep(Duration::from_millis(250));
            marks.push((started.elapsed(), transfer.bytes.load(Ordering::Relaxed)));
            let (time, bytes) = marks[marks.len() - 1];
            let (before, old) = marks[marks.len().saturating_sub(5)];
            show(live, phase, Some(mbps(bytes - old, time - before)));
        }
        finished.store(true, Ordering::Relaxed);
        latency = pinger.join().unwrap_or_default();
    });

    let (end, bytes) = marks[marks.len() - 1];
    let error = transfer.error.into_inner().unwrap_or_else(|e| e.into_inner());
    if let Some(error) = error.filter(|error| *error == TestError::Limited || bytes == 0) {
        return Err(error);
    }
    let (start, before) = steady(&marks);
    let used = transfer.bytes.load(Ordering::Relaxed);
    Ok(Measured {
        mbps: mbps(bytes - before, end - start),
        latency: median(latency),
        bytes: used,
    })
}

fn steady(marks: &[(Duration, u64)]) -> (Duration, u64) {
    let end = marks.last().map_or(Duration::ZERO, |mark| mark.0);
    let warm = WARMUP.min(end / 2);
    marks
        .iter()
        .rfind(|(time, _)| *time <= warm)
        .copied()
        .unwrap_or_default()
}

fn test(live: &watch::Sender<Snapshot>, scheduled: bool) -> Result<Speed> {
    show(live, Phase::Latency, None);
    let mut addresses = (HOST, 443).to_socket_addrs().map_err(failed)?;
    let address = addresses
        .find(SocketAddr::is_ipv4)
        .ok_or_else(|| failed("server not found"))?;
    let idle = (0..10)
        .filter_map(|_| {
            thread::sleep(Duration::from_millis(100));
            ping::measure(&address)
        })
        .collect();
    let down = transfer(live, address, Phase::Download, DOWN_LIMIT)?;
    let up = transfer(live, address, Phase::Upload, UP_LIMIT)?;
    Ok(Speed {
        time: now(),
        scheduled,
        down: down.mbps,
        up: up.mbps,
        idle_ms: median(idle),
        down_ms: down.latency,
        up_ms: up.latency,
        used: down.bytes + up.bytes,
    })
}

fn pretend(live: &watch::Sender<Snapshot>) -> Speed {
    show(live, Phase::Latency, None);
    thread::sleep(Duration::from_millis(500));
    for (phase, target) in [(Phase::Download, 62.0), (Phase::Upload, 18.0)] {
        for step in 1..=6 {
            show(live, phase, Some(target * (step as f32 / 6.0).sqrt()));
            thread::sleep(Duration::from_millis(250));
        }
    }
    Speed {
        time: now(),
        scheduled: false,
        down: 62.0,
        up: 18.0,
        idle_ms: Some(29.0),
        down_ms: Some(84.0),
        up_ms: Some(131.0),
        used: 80_000_000,
    }
}

fn due(now: i64, last: i64, hours: u32) -> bool {
    hours > 0 && now - last >= i64::from(hours) * 3600
}

pub fn run(requests: Receiver<()>, live: watch::Sender<Snapshot>, store: Arc<Store>) {
    let started = now();
    let mut attempt = started;
    loop {
        let scheduled = match requests.recv_timeout(Duration::from_secs(30)) {
            Ok(()) => false,
            Err(RecvTimeoutError::Timeout) => {
                let (hours, ready) = {
                    let live = live.borrow();
                    (
                        live.settings.speed_hours,
                        live.session == Session::Live && !live.demo,
                    )
                };
                let last = store.speeds(1).ok().and_then(|speeds| Some(speeds.first()?.time));
                let last = last
                    .unwrap_or(attempt)
                    .max(if attempt > started { attempt } else { 0 });
                if !ready || now() - started < SETTLE || !due(now(), last, hours) {
                    continue;
                }
                true
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        attempt = now();
        let demo = live.borrow().demo;
        live.send_modify(|s| s.test_error = None);
        let result = if demo {
            Ok(pretend(&live))
        } else {
            test(&live, scheduled)
        };
        let error = match result {
            Ok(speed) => store.add_speed(&speed).err().map(TestError::Failed),
            Err(error) => Some(error),
        };
        while requests.try_recv().is_ok() {}
        live.send_modify(|s| {
            s.testing = None;
            s.test_error = error;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warmup_is_left_out() {
        let marks: Vec<_> = (0..=8).map(|s| (Duration::from_secs(s), s * s * 1000)).collect();
        assert_eq!(steady(&marks), (Duration::from_secs(1), 1000));
        assert_eq!(steady(&marks[..2]), (Duration::ZERO, 0));
        assert_eq!(mbps(1_000_000, Duration::from_secs(2)), 4.0);
    }

    #[test]
    fn busy_server_is_told_apart() {
        assert_eq!(status(b"HTTP/1.1 200 OK\r\n"), Ok(()));
        assert_eq!(
            status(b"HTTP/1.1 429 Too Many Requests\r\n"),
            Err(TestError::Limited)
        );
        assert!(matches!(status(b"HTTP/1.1 503 x\r\n"), Err(TestError::Failed(_))));
    }

    #[test]
    fn schedule_is_off_at_zero() {
        assert!(!due(1_000_000, 0, 0));
        assert!(!due(3 * 3600 - 1, 0, 3));
        assert!(due(3 * 3600, 0, 3));
    }

    #[test]
    fn middle_value_is_taken() {
        assert_eq!(median(vec![90.0, 10.0, 20.0]), Some(20.0));
        assert_eq!(median(vec![]), None);
    }
}
