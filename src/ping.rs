use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use shared::Snapshot;
use tokio::sync::watch;

use crate::monitor::now;
use crate::store::Store;

const EVERY: Duration = Duration::from_secs(5);
const KEEP: usize = 60;
// tcp retries by itself after 1 s, count that as loss
const LOST: Duration = Duration::from_millis(950);

pub fn measure(target: &SocketAddr) -> Option<f32> {
    let started = Instant::now();
    TcpStream::connect_timeout(target, LOST).ok()?;
    Some(started.elapsed().as_secs_f32() * 1000.0)
}

pub fn push(live: &watch::Sender<Snapshot>, sample: Option<f32>) {
    live.send_modify(|s| {
        if s.pings.len() >= KEEP {
            s.pings.remove(0);
        }
        s.pings.push(sample);
    });
}

pub fn minute(samples: &[Option<f32>]) -> (Option<f32>, u32, u32) {
    let answered: Vec<f32> = samples.iter().flatten().copied().collect();
    let average = (!answered.is_empty()).then(|| answered.iter().sum::<f32>() / answered.len() as f32);
    (
        average,
        (samples.len() - answered.len()) as u32,
        samples.len() as u32,
    )
}

pub fn run(target: SocketAddr, live: watch::Sender<Snapshot>, store: Arc<Store>) {
    let mut current = now() / 60;
    let mut samples = Vec::new();
    loop {
        if now() / 60 != current {
            let (average, lost, count) = minute(&samples);
            if count > 0
                && let Err(error) = store.save_pings(&[(current * 60, average, lost, count)])
            {
                eprintln!("{error}");
            }
            samples.clear();
            current = now() / 60;
        }
        let sample = measure(&target);
        samples.push(sample);
        push(&live, sample);
        sleep(EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lost_pings_do_not_change_the_average() {
        assert_eq!(minute(&[Some(20.0), None, Some(40.0)]), (Some(30.0), 1, 3));
        assert_eq!(minute(&[None]), (None, 1, 1));
    }
}
