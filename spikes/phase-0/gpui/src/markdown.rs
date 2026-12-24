//! The Markdown view of GPUI Kit with the rules of section 4.3 of the spec. Nothing is opened: decisions are only logged.
use super::*;
use gpui_kit::component::text::{CaretAffinity, TextView, TextViewState};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

type Log = Arc<Mutex<BTreeMap<String, &'static str>>>;
#[derive(Clone)]
pub struct Doc { state: Entity<TextViewState>, folder: PathBuf, cache: Arc<Mutex<BTreeMap<String, Arc<Image>>>>, images: Log, links: Log, clicks: Arc<Mutex<Vec<String>>> }

fn link_rule(url: &str) -> &'static str {
    let scheme = url.split_once(':').map(|(s, _)| s.to_ascii_lowercase()).filter(|s| !s.contains(['/', '#', '?', '.']));
    match scheme.as_deref() { Some("http" | "https" | "mailto") => "open outside", Some(_) => "blocked", None if url.starts_with('#') => "anchor", None => "project file" }
}
/// An SVG can name other files, and GPUI reads them from anywhere on the disk. This keeps only the images embedded in it.
fn safe_svg(bytes: &[u8]) -> Option<Vec<u8>> {
    static FONTS: std::sync::LazyLock<Arc<usvg::fontdb::Database>> = std::sync::LazyLock::new(|| { let mut db = usvg::fontdb::Database::new(); db.load_system_fonts(); Arc::new(db) });
    let mut options = usvg::Options { fontdb: FONTS.clone(), ..Default::default() };
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    Some(usvg::Tree::from_data(bytes, &options).ok()?.to_string(&usvg::WriteOptions::default()).into_bytes())
}
/// Only files inside the project are read. The rest becomes a picture with the address, which never touches the network.
fn image(folder: &Path, url: &str) -> (&'static str, Arc<Image>) {
    let local = || {
        // Before touching the disk: on Windows, looking up `//host/file` or `\\host\file` already connects to that host.
        if !Path::new(url).components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir | Component::ParentDir)) { return None; }
        let path = folder.join(url).canonicalize().ok().filter(|p| p.starts_with(folder))?;
        let format = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() { "png" => ImageFormat::Png, "jpg" | "jpeg" => ImageFormat::Jpeg, "gif" => ImageFormat::Gif, "webp" => ImageFormat::Webp, "svg" => ImageFormat::Svg, _ => return None };
        let bytes = std::fs::read(path).ok()?;
        Some(Image::from_bytes(format, if format == ImageFormat::Svg { safe_svg(&bytes)? } else { bytes }))
    };
    if let Some(i) = local() { return ("local", Arc::new(i)); }
    let short: String = url.chars().take(60).collect();
    let text = short.replace('&', "&amp;").replace('<', "&lt;");
    let w = 16 + 7 * short.chars().count();
    let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="20"><rect width="{w}" height="20" rx="4" fill="#eee"/><text x="8" y="14" font-size="11" font-family="Menlo, Consolas, DejaVu Sans Mono, monospace" fill="#555">{text}</text></svg>"##);
    ("blocked", Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes())))
}
/// What a heading shows, without tags, link addresses and entities.
fn shown(title: &str) -> String {
    let (mut out, mut rest) = (String::new(), title);
    while let Some(i) = rest.find(['<', '&', ']']) {
        out += &rest[..i];
        let (from, end) = match &rest[i..] { s if s.starts_with('<') => (s, '>'), s if s.starts_with('&') => (s, ';'), s if s.starts_with("](") => (s, ')'), s => { rest = &s[1..]; continue } };
        rest = from.find(end).map_or(&from[1..], |e| &from[e + 1..]);
    }
    out + rest
}
/// The heading that `#anchor` names, as an offset in the source. Same rule as GitHub, without repeated headings.
fn heading(source: &str, anchor: &str) -> Option<usize> {
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        let title = line.trim_start_matches('#');
        if title.len() < line.len() {
            let slug: String = shown(title).trim().to_lowercase().chars().filter(|c| c.is_alphanumeric() || " -_".contains(*c)).map(|c| if c == ' ' { '-' } else { c }).collect();
            if slug == anchor { return Some(at + line.len() - title.trim_start().len()); }
        }
        at += line.len();
    }
    None
}

impl Doc {
    pub fn view(&self) -> impl IntoElement + use<> {
        let (d, l, c) = (self.clone(), self.links.clone(), self.clicks.clone());
        div().size_full().p_4().child(TextView::new(&self.state).selectable(true).scrollable(true)
            .image_source(move |url| ImageSource::Image(d.cache.lock().unwrap().entry(url.to_string()).or_insert_with(|| {
                let (rule, source) = image(&d.folder, url);
                d.images.lock().unwrap().insert(url.to_string(), rule);
                source
            }).clone()))
            .link(move |link, _| { l.lock().unwrap().insert(link.url.to_string(), link_rule(&link.url)); Some(link.clone()) })
            .on_link_click(move |url, _, _, _| c.lock().unwrap().push(format!("{url} -> {}", link_rule(url)))))
    }
}

impl Bench {
    async fn wait(&mut self, ms: u64) { self.cx.background_executor().timer(Duration::from_millis(ms)).await; self.painted().await }
    fn save(&mut self, _name: &str) {
        #[cfg(feature = "shots")]
        self.update(|w, _| w.render_to_image()).unwrap().save(format!("{}/{_name}.png", std::env::var("SHOTS").unwrap())).unwrap();
    }
    pub async fn markdown(&mut self) {
        for doc in std::env::var("DOCS").expect("DOCS").split(',') {
            let (folder, file) = doc.split_once(':').unwrap();
            let folder = Path::new(folder).canonicalize().unwrap();
            let name = folder.file_name().unwrap().to_string_lossy().to_string();
            let text = std::fs::read_to_string(folder.join(file)).unwrap();
            let t = Instant::now();
            let mut made = None;
            let open = self.show(|_, cx| {
                let d = Doc { state: cx.new(|cx| TextViewState::markdown(&text, cx).hit_testable(true)), folder, cache: Default::default(), images: Default::default(), links: Default::default(), clicks: Default::default() };
                made = Some(d.clone());
                Shown::Doc(d)
            }).await;
            let d = made.unwrap();
            let s = d.state.clone();
            while self.update(|_, cx| s.read(cx).is_parsing()) { self.frame().await; }
            self.painted().await;
            let parsed = t.elapsed().as_millis();
            self.wait(400).await;
            self.save(&format!("{name}-0"));
            let mut out = json!({ "name": name, "kb": text.len() / 1024, "open": open.round(), "parsed": parsed });
            #[cfg(not(feature = "shots"))]
            { out["wheel"] = self.frames(90, &mut |w, cx, _| wheel(w, cx, 0., -120.)).await; out["wheel_again"] = self.frames(90, &mut |w, cx, _| wheel(w, cx, 0., -120.)).await; out["resize"] = self.resize().await; }
            #[cfg(feature = "shots")]
            for page in 1..5 {
                self.update(|w, cx| wheel(w, cx, 0., -700.));
                self.wait(400).await;
                self.save(&format!("{name}-{page}"));
            }
            // Every heading must be found by its anchor, and the last one must scroll into view.
            let anchors: Vec<_> = d.links.lock().unwrap().keys().filter_map(|k| k.strip_prefix('#')).map(str::to_string).collect();
            let found: Vec<_> = anchors.iter().filter_map(|a| heading(&text, a)).collect();
            out["anchors"] = json!([found.len(), anchors.len()]);
            if let Some(&offset) = found.iter().max() {
                let t = Instant::now();
                let ok = self.update(|_, cx| s.update(cx, |s, cx| { let r = s.rendered_text().range_for_source(offset..offset + 1)?; s.reveal_range(r, cx).ok() })).is_some();
                self.painted().await;
                // The view reveals a line at the nearest edge, so move the heading to the top.
                let y = |b: &mut Self| b.update(|_, cx| s.read(cx).bounds_for_source_offset(offset, CaretAffinity::Downstream)).map(|b| b.origin.y);
                let first = y(self);
                if let Some(y) = first { self.update(|_, cx| s.update(cx, |s, cx| { s.list_state().scroll_by(y - px(24.)); cx.notify() })); }
                self.painted().await;
                let took = t.elapsed().as_millis();
                self.wait(300).await;
                out["reveal"] = json!([ok, took, first.map(f32::from), y(self).map(f32::from)]);
                self.save(&format!("{name}-anchor"));
            }
            if name == "markdown" {
                self.update(|w, cx| wheel(w, cx, 0., 1e6));
                self.wait(300).await;
                for label in ["[javascript]", "[file]", "[data]", "[custom]", "[web]", "[mail]", "[relative]", "[outside]", "[anchor]", ">rawjs", "[upper]", "<https://example.com/auto", "[lie]"] {
                    let at = text.find(label).unwrap() + 3;
                    let before = d.clicks.lock().unwrap().len();
                    let Some(b) = self.update(|_, cx| s.read(cx).bounds_for_source_offset(at, CaretAffinity::Downstream)) else { d.clicks.lock().unwrap().push(format!("{label}: not found on screen")); continue };
                    let position = point(b.origin.x + px(1.), b.center().y);
                    self.update(|w, cx| {
                        w.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, ..Default::default() }), cx);
                        w.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { position, button: MouseButton::Left, click_count: 1, ..Default::default() }), cx);
                        w.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { position, button: MouseButton::Left, click_count: 1, ..Default::default() }), cx);
                    });
                    self.painted().await;
                    let mut c = d.clicks.lock().unwrap();
                    if c.len() == before { c.push(format!("{label}: click did nothing")); }
                }
                out["clicks"] = json!(*d.clicks.lock().unwrap());
                out["links"] = json!(*d.links.lock().unwrap());
                out["rendered"] = json!(self.update(|_, cx| s.read(cx).rendered_text().as_str().to_string()));
            }
            out["images"] = json!(*d.images.lock().unwrap());
            println!("{out}");
            self.show(|_, _| Shown::Empty).await;
        }
    }
}
