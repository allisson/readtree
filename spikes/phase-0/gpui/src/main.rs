//! The viewer measurements of ../viewer, on GPUI. Same texts, window size and scroll steps.
//! MODE=bench measures frames, MODE=shots (feature "shots") times the colors and saves pictures to SHOTS.
//! MODE=try opens the large diff to scroll by hand, and prints the late frames of each scroll.
//! Any other value opens an empty window for SECS seconds.
//! MODE=markdown opens each `folder:file` of DOCS (separated by commas).
extern crate gpui_kit as gpui;
mod markdown;
use futures::channel::oneshot;
use gpui_kit::component::diff::{Diff, DiffFile, DiffLinePosition, DiffMode, DiffSide, DiffState};
use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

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
const LINES: usize = 20_000;
fn pair() -> (String, String) {
    let line = |i: usize, v: &str| format!("  const field{i} = compute(\"{v}\", {i});\n");
    ((0..LINES).map(|i| line(i, "old")).collect(), (0..LINES).map(|i| line(i, if i % 4 == 0 { "new" } else { "old" })).collect())
}
/// The core computes the changes. The component only receives a patch, here with the whole file as context.
fn patch() -> (String, usize) {
    let (a, b) = pair();
    let input = imara_diff::InternedInput::new(a.as_str(), b.as_str());
    let hunks: Vec<_> = imara_diff::Diff::compute(imara_diff::Algorithm::Histogram, &input).hunks().collect();
    let (x, y): (Vec<_>, Vec<_>) = (a.lines().collect(), b.lines().collect());
    let mut out = format!("--- a/x.js\n+++ b/x.js\n@@ -1,{} +1,{} @@\n", x.len(), y.len());
    let mut at = 0;
    let mut put = |sign: char, lines: &[&str]| for l in lines { out.push(sign); out += l; out.push('\n'); };
    for h in &hunks {
        put(' ', &x[at..h.before.start as usize]);
        put('-', &x[h.before.start as usize..h.before.end as usize]);
        put('+', &y[h.after.start as usize..h.after.end as usize]);
        at = h.before.end as usize;
    }
    put(' ', &x[at..]);
    (out, hunks.len())
}

enum Shown { Empty, Doc(markdown::Doc), File(Entity<EditorState>), Diff(Entity<DiffState>) }
struct Host(Shown);
impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let el = div().size_full().bg(white());
        match &self.0 {
            Shown::Empty => el,
            Shown::Doc(d) => el.child(d.view()),
            Shown::File(s) => el.child(Editor::new(s).readonly(true).h(relative(1.)).appearance(false)),
            Shown::Diff(s) => el.child(Diff::new(s).size_full()),
        }
    }
}

struct Bench { host: Entity<Host>, cx: AsyncWindowContext }
type Step<'a> = &'a mut dyn FnMut(&mut Window, &mut App, usize);

fn stats(times: &[f64]) -> Value {
    let round = |n: f64| (n * 10.).round() / 10.;
    json!({ "avg": round(times.iter().sum::<f64>() / times.len() as f64), "worst": round(times.iter().fold(0., |a, b| b.max(a))), "late": times.iter().filter(|t| **t > 25.).count() })
}
fn wheel(window: &mut Window, cx: &mut App, x: f32, y: f32) {
    let size = window.viewport_size();
    window.dispatch_event(PlatformInput::Scroll(ScrollEvent { position: point(size.width * 0.7, size.height / 2.), delta: ScrollDelta::Pixels(point(px(x), px(y))), ..Default::default() }), cx);
}

impl Bench {
    fn update<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R { self.cx.update(f).unwrap() }
    /// Same meaning as requestAnimationFrame.
    async fn frame(&mut self) {
        let (tx, rx) = oneshot::channel();
        self.update(|w, _| w.on_next_frame(move |_, _| { let _ = tx.send(()); }));
        if rx.await.is_err() { std::future::pending::<()>().await } // the window closed, and the app is about to quit
    }
    async fn painted(&mut self) { self.frame().await; self.frame().await; }
    async fn show(&mut self, build: impl FnOnce(&mut Window, &mut App) -> Shown) -> f64 {
        let (t, host) = (Instant::now(), self.host.clone());
        self.update(|w, cx| {
            let shown = build(w, cx);
            // The diff first draws only as wide as its text, and asks for the full width in a way that GPUI drops while drawing.
            // Until something else redraws it, the wheel does nothing on the right side. The first of the two frames comes before the first draw.
            if let Shown::Diff(s) = &shown { let s = s.clone(); w.on_next_frame(move |w, _| w.on_next_frame(move |_, cx| s.update(cx, |_, cx| cx.notify()))) }
            host.update(cx, |h, cx| { h.0 = shown; cx.notify() })
        });
        self.painted().await;
        t.elapsed().as_secs_f64() * 1000.
    }
    /// Time between frames while `step` moves the view, and the time GPUI spent building each frame.
    async fn frames(&mut self, n: usize, step: Step<'_>) -> Value {
        self.painted().await;
        let (mut times, mut last) = (vec![], Instant::now());
        let mut draws = profiler::FrameTimingCollector::new();
        for i in 1..=n {
            self.update(|w, cx| step(w, cx, i));
            self.frame().await;
            times.push(last.elapsed().as_secs_f64() * 1000.);
            last = Instant::now();
        }
        self.painted().await;
        let draw: Vec<f64> = draws.collect_unseen().iter().filter_map(|e| match e { profiler::FrameEvent::Draw(d) => Some((d.draw_end - d.draw_start).as_secs_f64() * 1000.), _ => None }).collect();
        let mut v = stats(&times);
        v["draws"] = json!(draw.len());
        v["draw"] = stats(&draw);
        v
    }

    fn editor(text: &str, colors: bool, wrap: bool, window: &mut Window, cx: &mut App) -> Entity<EditorState> {
        let text = SharedString::from(text.to_string());
        cx.new(|cx| EditorState::new(window, cx).language(if colors { "javascript" } else { "text" }).line_number(true).soft_wrap(wrap).default_value(text))
    }

    async fn file(&mut self, name: &str, text: &str, colors: bool, wrap: bool) {
        let mut state = None;
        let open = self.show(|w, cx| { let s = Self::editor(text, colors, wrap, w, cx); state = Some(s.clone()); Shown::File(s) }).await;
        let s = state.unwrap();
        // The wrap of a big file may still be running, so wait before measuring the scroll.
        self.cx.background_executor().timer(Duration::from_millis(1500)).await;
        self.update(|_, cx| s.update(cx, |s, cx| s.set_scroll_y_f64(-1e9, cx)));
        self.painted().await;
        let max = -self.update(|_, cx| s.read(cx).scroll_y_f64());
        self.update(|_, cx| s.update(cx, |s, cx| s.set_scroll_y_f64(0., cx)));
        let one_line = max < 1.;
        let mut out = json!({ "name": name, "open": open.round(), "range": max.round() });
        if one_line {
            out["wheel_x"] = self.frames(90, &mut |w, cx, _| wheel(w, cx, -120., 0.)).await;
            out["moved"] = json!(self.update(|_, cx| f32::from(s.read(cx).scroll_offset().x)));
            out["jump_x"] = self.frames(60, &mut |_, cx, i| s.update(cx, |s, cx| s.set_scroll_offset(point(px(-2_000_000. * i as f32 / 60.), px(0.)), cx))).await;
        } else {
            out["wheel"] = self.frames(90, &mut |w, cx, _| wheel(w, cx, 0., -120.)).await;
            out["moved"] = json!(self.update(|_, cx| s.read(cx).scroll_y_f64()));
            out["jump"] = self.frames(60, &mut |_, cx, i| s.update(cx, |s, cx| s.set_scroll_y_f64(-max * i as f64 / 60., cx))).await;
        }
        let t = Instant::now();
        self.update(|_, cx| s.update(cx, |s, cx| s.set_search_query("value1", false, cx)));
        out["find"] = json!(t.elapsed().as_millis());
        out["resize"] = self.resize().await;
        println!("{out}");
        self.show(|_, _| Shown::Empty).await;
    }
    /// Resizes an empty window and one with a file. windows.ps1 reads the times that the patched GPUI writes between the two marks.
    async fn resize_probe(&mut self) {
        profiler::set_trace_enabled(true);
        for name in ["empty", "5mb-plain"] {
            self.show(|w, cx| if name == "empty" { Shown::Empty } else { Shown::File(Self::editor(&code(5_000_000, "\n"), false, false, w, cx)) }).await;
            self.cx.background_executor().timer(Duration::from_millis(1500)).await;
            eprintln!("probe begin-{name} 0");
            let narrow = self.frames(60, &mut |w, _, i| w.resize(size(px(1200. - 5. * i as f32), px(800.)))).await;
            let widen = self.frames(60, &mut |w, _, i| w.resize(size(px(900. + 5. * i as f32), px(800.)))).await;
            eprintln!("probe end 0");
            println!("{}", json!({ "content": name, "narrow": narrow, "widen": widen }));
        }
    }
    /// Narrows the window by 10 px per frame, as when dragging its edge.
    async fn resize(&mut self) -> Value {
        let v = self.frames(30, &mut |w, _, i| w.resize(size(px(1200. - 10. * i as f32), px(800.)))).await;
        self.update(|w, _| w.resize(size(px(1200.), px(800.))));
        self.painted().await;
        v
    }

    fn diff_state(text: &str, mode: DiffMode, cx: &mut App) -> Entity<DiffState> {
        let files = DiffFile::parse(text).unwrap();
        cx.new(|cx| DiffState::new(files, cx).with_mode(mode).with_context_lines(Some(3)))
    }
    async fn diff(&mut self, name: &str, text: &str, blocks: usize, mode: DiffMode) {
        let mut state = None;
        let open = self.show(|_, cx| { let s = Self::diff_state(text, mode, cx); state = Some(s.clone()); Shown::Diff(s) }).await;
        let s = state.unwrap();
        let top = |cx: &App| s.read(cx).top_visible_line(DiffSide::Modified).map(|p| p.line());
        // Straight after opening, while the colors are still being prepared, and again after them.
        let first = self.frames(90, &mut |w, cx, _| wheel(w, cx, 0., -120.)).await;
        self.cx.background_executor().timer(Duration::from_millis(1500)).await;
        let wheel = self.frames(90, &mut |w, cx, _| wheel(w, cx, 0., -120.)).await;
        let at = self.update(|_, cx| top(cx));
        let jump = self.frames(60, &mut |_, cx, i| s.update(cx, |s, cx| s.scroll_to_line(DiffLinePosition::new("x.js", DiffSide::Modified, LINES * i / 60), cx))).await;
        let end = self.update(|_, cx| top(cx));
        let changed = self.update(|_, cx| (s.read(cx).files()[0].additions(), s.read(cx).files()[0].deletions()));
        let resize = self.resize().await;
        println!("{}", json!({ "name": name, "open": open.round(), "blocks": blocks, "changed": changed, "wheel_at_open": first, "wheel": wheel, "line_after_wheel": at, "jump": jump, "line_after_jump": end, "resize": resize }));
        self.show(|_, _| Shown::Empty).await;
    }

    /// Counts only the frames near a change of the first visible line, so that waiting for the person is not measured.
    async fn by_hand(&mut self) {
        let mut state = None;
        self.show(|_, cx| { let s = Self::diff_state(&patch().0, DiffMode::Split, cx); state = Some(s.clone()); Shown::Diff(s) }).await;
        let s = state.unwrap();
        let (mut last, mut line, mut still, mut times) = (Instant::now(), None, 0, vec![]);
        loop {
            self.frame().await;
            let ms = last.elapsed().as_secs_f64() * 1000.;
            last = Instant::now();
            let now = self.update(|w, cx| s.read(cx).top_visible_line(DiffSide::Modified).map(|p| (p.line(), w.viewport_size())));
            if now == line { still += 1 } else { still = 0; line = now }
            if still < 6 { times.push(ms) } else if times.len() > 30 { println!("moved frames={} line={line:?} {}", times.len(), stats(&times)); times.clear() } else { times.clear() }
        }
    }

    async fn bench(&mut self) {
        profiler::set_trace_enabled(true);
        let (big, line, mb) = (code(5_000_000, "\n"), code(3_000_000, ""), code(1_000_000, "\n"));
        let (text, blocks) = patch();
        let only = std::env::var("ONLY").unwrap_or_default();
        for (name, text, colors, wrap) in [("1mb-colors", &mb, true, false), ("5mb-plain", &big, false, false), ("5mb-colors", &big, true, false), ("5mb-plain-wrap", &big, false, true), ("3mb-one-line-plain", &line, false, false), ("3mb-one-line-plain-wrap", &line, false, true), ("3mb-one-line-colors", &line, true, false)] {
            if name.contains(&only) { self.file(name, text, colors, wrap).await; }
        }
        for (name, mode) in [("diff-unified", DiffMode::Unified), ("diff-side", DiffMode::Split)] {
            if name.contains(&only) { self.diff(name, &text, blocks, mode).await; }
        }
    }

    #[cfg(feature = "shots")]
    async fn shots(&mut self) {
        let dir = std::env::var("SHOTS").expect("SHOTS is the folder for the pictures");
        let (big, text) = (code(5_000_000, "\n"), patch().0);
        // The left of the code, away from the diff backgrounds, has colors when enough pixels are far from gray.
        let colored = |i: &image::RgbaImage| i.pixels().filter(|p| p.0[..3].iter().max().unwrap() - p.0[..3].iter().min().unwrap() > 90).count();
        for name in ["5mb-colors", "3mb-one-line-colors", "diff-unified", "diff-side"] {
            let t = Instant::now();
            let line = code(3_000_000, "");
            let mut file = None;
            let mut diff = None;
            self.show(|w, cx| match name {
                "5mb-colors" | "3mb-one-line-colors" => { let s = Self::editor(if name.starts_with('5') { &big } else { &line }, true, false, w, cx); file = Some(s.clone()); Shown::File(s) }
                _ => { let s = Self::diff_state(&text, if name == "diff-side" { DiffMode::Split } else { DiffMode::Unified }, cx); diff = Some(s.clone()); Shown::Diff(s) }
            }).await;
            let mut seen = vec![];
            for middle in [false, true] {
                let t = if middle { Instant::now() } else { t };
                if middle { self.update(|_, cx| {
                    if let Some(s) = &file { s.update(cx, |s, cx| s.set_scroll_y_f64(-400_000., cx)) }
                    if let Some(s) = &diff { s.update(cx, |s, cx| s.scroll_to_line(DiffLinePosition::new("x.js", DiffSide::Modified, LINES / 2), cx)) }
                }) }
                let mut log: Vec<(u128, usize)> = vec![];
                while t.elapsed() < Duration::from_millis(3000) {
                    self.frame().await;
                    let img = self.update(|w, _| w.render_to_image()).unwrap();
                    let n = colored(&img);
                    if log.last().is_none_or(|l| l.1.abs_diff(n) > 200) { log.push((t.elapsed().as_millis(), n)); }
                    if t.elapsed() > Duration::from_millis(2800) { img.save(format!("{dir}/{name}-{}.png", if middle { "middle" } else { "top" })).unwrap(); break; }
                }
                seen.push(log);
            }
            println!("{}", json!({ "name": name, "colored_pixels_ms_after_open": seen[0], "after_jump": seen[1] }));
        }
    }
    #[cfg(not(feature = "shots"))]
    async fn shots(&mut self) { panic!("build with --features shots") }
}

fn main() {
    let start = Instant::now();
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let bounds = Bounds::new(point(px(200.), px(100.)), size(px(1200.), px(800.)));
        // On top and without the frame limits, so that working in another window does not change the numbers.
        let mode = std::env::var("MODE").unwrap_or_default();
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), focus: mode == "try", kind: if mode == "try" { WindowKind::Normal } else { WindowKind::PopUp }, inactive_frame_interval: None, low_power_frame_interval: None, thermal_frame_interval: None, ..Default::default() };
        gpui_kit::open_window(options, cx, move |window, cx| {
            let host = cx.new(|_| Host(Shown::Empty));
            let view = host.clone();
            window.spawn(cx, async move |cx| {
                let mut b = Bench { host, cx: cx.clone() };
                b.painted().await;
                println!("ready_ms={} pid={}", start.elapsed().as_millis(), std::process::id());
                match mode.as_str() {
                    "bench" => b.bench().await,
                    "try" => b.by_hand().await,
                    "resize" => b.resize_probe().await,
                    "markdown" => b.markdown().await,
                    "shots" => b.shots().await,
                    _ => b.cx.background_executor().timer(Duration::from_secs(std::env::var("SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(10))).await,
                }
                b.update(|_, cx| cx.quit());
            }).detach();
            view
        }).detach_and_log_err(cx);
    });
}
