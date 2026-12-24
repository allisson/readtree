use grep_searcher::{BinaryDetection, SearcherBuilder, Sink, SinkMatch};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::Instant;
const MAX_FILE: u64 = 5 * 1024 * 1024;

struct Count<'a> { hits: &'a AtomicUsize, first: &'a AtomicUsize, t: Instant }
impl Sink for Count<'_> {
    type Error = std::io::Error;
    fn matched(&mut self, _: &grep_searcher::Searcher, _: &SinkMatch<'_>) -> Result<bool, Self::Error> {
        if self.hits.fetch_add(1, Relaxed) == 0 { self.first.store(self.t.elapsed().as_micros() as usize, Relaxed); }
        Ok(true)
    }
}

/// Literal search that counts every matching line (no 2,000 limit, to measure the worst case).
/// CANCEL_MS=n cancels after n ms and reports how long the walk took to stop.
pub fn run(lib: &str, dir: &str, term: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (hits, first, files, bytes) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let cancel = AtomicBool::new(false);
    let matcher = grep_regex::RegexMatcherBuilder::new().fixed_strings(true).build(term)?;
    let t = Instant::now();
    let cancel_ms = std::env::var("CANCEL_MS").ok().and_then(|v| v.parse::<u64>().ok());
    std::thread::scope(|s| {
        if let Some(ms) = cancel_ms {
            let c = &cancel;
            s.spawn(move || { std::thread::sleep(std::time::Duration::from_millis(ms)); c.store(true, Relaxed) });
        }
        // `hidden(false)` includes hidden files; `ignore(false)` turns off .ignore. .rgignore is only read by the rg binary.
        ignore::WalkBuilder::new(dir).hidden(false).ignore(false).follow_links(false).threads(8)
            .filter_entry(|e| e.file_name() != ".git").build_parallel().run(|| {
            let mut searcher = SearcherBuilder::new().binary_detection(BinaryDetection::quit(0)).line_number(true).build();
            let (matcher, hits, first, files, bytes, cancel) = (&matcher, &hits, &first, &files, &bytes, &cancel);
            let finder = memchr::memmem::Finder::new(term);
            Box::new(move |e| {
                if cancel.load(Relaxed) { return ignore::WalkState::Quit; }
                let Ok(e) = e else { return ignore::WalkState::Continue };
                if !e.file_type().is_some_and(|t| t.is_file()) { return ignore::WalkState::Continue; }
                let len = e.metadata().map_or(0, |m| m.len());
                if len > MAX_FILE { return ignore::WalkState::Continue; }
                files.fetch_add(1, Relaxed);
                bytes.fetch_add(len as usize, Relaxed);
                if lib == "grep" {
                    let _ = searcher.search_path(matcher, e.path(), Count { hits, first, t });
                } else if let Ok(buf) = std::fs::read(e.path()) {
                    if memchr::memchr(0, &buf).is_some() { return ignore::WalkState::Continue; }
                    let mut at = 0;
                    while let Some(i) = finder.find(&buf[at..]) {
                        if hits.fetch_add(1, Relaxed) == 0 { first.store(t.elapsed().as_micros() as usize, Relaxed); }
                        match memchr::memchr(b'\n', &buf[at + i..]) { Some(n) => at += i + n + 1, None => break }
                    }
                }
                ignore::WalkState::Continue
            })
        });
    });
    println!("lib={lib} files={} mb={} lines={} first_ms={:.1} total_ms={}", files.into_inner(), bytes.into_inner() / 1_000_000, hits.into_inner(), first.into_inner() as f64 / 1000., t.elapsed().as_millis());
    Ok(())
}
