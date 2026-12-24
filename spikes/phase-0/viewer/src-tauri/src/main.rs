//! MODE=bench runs the measurements and quits. Any other value opens an empty window for SECS seconds.
use std::{sync::OnceLock, time::{Duration, Instant}};
static START: OnceLock<Instant> = OnceLock::new();

fn code(bytes: usize, sep: &str) -> String {
    let mut s = String::with_capacity(bytes + 100);
    let mut i = 0;
    while s.len() < bytes {
        s += &format!("export function name{i}(value{i}, other) {{ return value{i} * {i} + \"text {i}\".length; }}{sep}");
        i += 1;
    }
    s
}
/// 20,000 lines where every 4th line changes: 5,000 changed lines in 5,000 blocks, the worst case.
fn pair() -> (String, String) {
    let line = |i: usize, v: &str| format!("  const field{i} = compute(\"{v}\", {i});\n");
    ((0..20_000).map(|i| line(i, "old")).collect(), (0..20_000).map(|i| line(i, if i % 4 == 0 { "new" } else { "old" })).collect())
}

#[tauri::command]
fn sample(name: String) -> tauri::ipc::Response {
    tauri::ipc::Response::new(match name.as_str() {
        "big" => code(5_000_000, "\n"),
        "1mb" => code(1_000_000, "\n"),
        "oneline" => code(3_000_000, ""),
        "diff-old" => pair().0,
        _ => pair().1,
    }.into_bytes())
}
#[tauri::command]
fn hunks() -> Vec<[u32; 4]> {
    let (a, b) = pair();
    let input = imara_diff::InternedInput::new(a.as_str(), b.as_str());
    imara_diff::Diff::compute(imara_diff::Algorithm::Histogram, &input).hunks().map(|h| [h.before.start, h.before.end, h.after.start, h.after.end]).collect()
}
#[tauri::command]
fn ready(agent: String) -> String {
    println!("ready_ms={} pid={} agent={agent}", START.get().unwrap().elapsed().as_millis(), std::process::id());
    std::env::var("MODE").unwrap_or_default()
}
#[tauri::command]
fn report(line: String) { println!("{line}"); }
#[tauri::command]
fn quit(app: tauri::AppHandle) { app.exit(0) }

fn main() {
    START.set(Instant::now()).unwrap();
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![sample, hunks, ready, report, quit])
        .setup(|app| {
            if std::env::var("MODE").as_deref() != Ok("bench") {
                let (h, secs) = (app.handle().clone(), std::env::var("SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(10));
                std::thread::spawn(move || { std::thread::sleep(Duration::from_secs(secs)); h.exit(0) });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .unwrap();
}
