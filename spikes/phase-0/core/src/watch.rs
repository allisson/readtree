use notify::{RecursiveMode, Watcher};
use std::time::{Duration, Instant};

/// Prints how long the recursive watch took to start, then each event with its time.
pub fn run(dir: &str, secs: u64) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (tx, rx) = std::sync::mpsc::channel();
    // By default Linux also reports reads, so the app would react to its own searches. CORE leaves them out.
    let config = notify::Config::default().with_event_kinds(notify::EventKindMask::CORE);
    let mut w = notify::RecommendedWatcher::new(tx, config)?;
    let t = Instant::now();
    w.watch(std::path::Path::new(dir), RecursiveMode::Recursive)?;
    println!("ready_ms={}", t.elapsed().as_millis());
    let end = Instant::now() + Duration::from_secs(secs);
    let mut n = 0;
    while let Ok(e) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
        n += 1;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis();
        if n <= 40 { println!("{now} {e:?}"); }
    }
    println!("events={n}");
    Ok(())
}
