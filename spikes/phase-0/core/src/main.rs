//! Phase 0 throwaway prototype. Usage: phase0-core <command> <args>, see `main`.
mod git;
mod search;
mod watch;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = a.iter().map(String::as_str).collect();
    let t = std::time::Instant::now();
    let r = match a[..] {
        ["status", lib, dir] => git::status(lib, dir).map(|l| l.iter().for_each(|l| println!("{l}"))),
        ["diff", lib, dir, path] => git::diff(lib, dir, path),
        ["search", lib, dir, term] => search::run(lib, dir, term),
        ["watch", dir, secs] => watch::run(dir, secs.parse().unwrap()),
        _ => Err("usage: status|diff <gix|gix-raw|git2> <dir> [path] | search <grep|memchr> <dir> <term> | watch <dir> <secs>".into()),
    };
    eprintln!("ms={}", t.elapsed().as_millis());
    if let Err(e) = r {
        eprintln!("error: {e:?}");
        std::process::exit(1);
    }
}
