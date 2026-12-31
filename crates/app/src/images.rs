//! The images of one document (docs/spec.md, D4), read when they come to the screen, and the one of a tab
//! (C12).

use gpui::prelude::*;
use gpui::{
    App, Context, Entity, EntityId, Image, ImageCacheError, ImageFormat, RenderImage, Role,
    SharedString, SvgRenderer, Task, div, img,
};
use gpui_kit::TestSupportExt as _;
use readtree_core::{Changes, Core, Error, ImageKind, ProjectId, RelPath, RemoteImage};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// Empty while the image is still being read.
type Shown = Option<Result<Arc<RenderImage>, ImageCacheError>>;

type Read = Result<readtree_core::Image, Error>;

/// How many images come from other sites at the same time.
const MAX_LOADING: usize = 4;

/// shortcut: every image that was on the screen stays in memory until its tab closes. Let go of the
/// ones far from the page if a document with many large ones ever takes too much.
pub struct Images {
    core: Arc<Core>,
    project: ProjectId,
    document: RelPath,
    /// By the address in the document.
    all: HashMap<SharedString, (Option<RelPath>, Shown)>,
    /// The person asked for the images of other sites.
    remote: bool,
    /// The sites of the ones that did not load because nobody asked, in the order of the page.
    blocked: Vec<SharedString>,
    /// The ones that wait for others to load.
    waiting: VecDeque<(SharedString, RemoteImage)>,
    loading: usize,
}

impl Images {
    pub fn new(
        core: Arc<Core>,
        project: ProjectId,
        document: RelPath,
        cx: &mut Context<Self>,
    ) -> Self {
        // GPUI keeps a copy of what it drew.
        cx.on_release(|this, cx| {
            for (_, (_, shown)) in this.all.drain() {
                release(shown, cx);
            }
        })
        .detach();
        Self {
            core,
            project,
            document,
            all: HashMap::new(),
            remote: false,
            blocked: vec![],
            waiting: VecDeque::new(),
            loading: 0,
        }
    }

    /// The sites with images that wait for the person, as far as the page was shown.
    pub fn blocked(&self) -> &[SharedString] {
        &self.blocked
    }

    /// Loads the images of other sites too, from now on.
    pub fn load_remote(&mut self, view: EntityId, cx: &mut Context<Self>) {
        self.remote = true;
        self.blocked.clear();
        // The page asks for them again.
        self.all
            .retain(|address, _| RemoteImage::parse(address).is_none());
        App::notify(cx, view);
        cx.notify();
    }

    /// The image at `address`. `view` is drawn again when it comes.
    pub fn get(&mut self, address: &SharedString, view: EntityId, cx: &mut Context<Self>) -> Shown {
        if let Some((_, shown)) = self.all.get(address) {
            return shown.clone();
        }
        let file = self.document.follow(address).ok().map(|(file, _)| file);
        let shown = match (&file, RemoteImage::parse(address)) {
            (Some(file), _) => {
                self.read(address.clone(), file.clone(), view, cx);
                None
            }
            (None, Some(image)) if self.remote => {
                self.waiting.push_back((address.clone(), image));
                self.load_next(view, cx);
                None
            }
            (None, remote) => {
                if let Some(image) = remote {
                    let site = SharedString::from(image.site().to_string());
                    if !self.blocked.contains(&site) {
                        self.blocked.push(site);
                        // The page is being drawn now, and the notice about them is above it.
                        let this = cx.entity();
                        cx.defer(move |cx| this.update(cx, |_, cx| cx.notify()));
                    }
                }
                Some(Err(ImageCacheError::Asset("not in the project".into())))
            }
        };
        self.all.insert(address.clone(), (file, shown.clone()));
        shown
    }

    /// Reads again the ones that `changes` reach. Until then, the ones on the screen stay.
    pub fn refresh(&mut self, changes: &Changes, view: EntityId, cx: &mut Context<Self>) {
        let changed = |(address, (file, _)): (&SharedString, &(Option<RelPath>, Shown))| {
            let file = file.clone().filter(|file| changes.reach(file))?;
            Some((address.clone(), file))
        };
        let changed: Vec<_> = self.all.iter().filter_map(changed).collect();
        for (address, file) in changed {
            self.read(address, file, view, cx);
        }
    }

    fn load_next(&mut self, view: EntityId, cx: &mut Context<Self>) {
        if self.loading == MAX_LOADING {
            return;
        }
        let Some((address, image)) = self.waiting.pop_front() else {
            return;
        };
        self.loading += 1;
        let shown = self.show(address, image.load(), view, cx);
        cx.spawn(async move |this, cx| {
            shown.await;
            let _ = this.update(cx, |this, cx| {
                this.loading -= 1;
                this.load_next(view, cx);
            });
        })
        .detach();
    }

    fn read(
        &mut self,
        address: SharedString,
        file: RelPath,
        view: EntityId,
        cx: &mut Context<Self>,
    ) {
        let (core, project) = (self.core.clone(), self.project);
        let read = async move { core.image(project, &file) };
        self.show(address, read, view, cx).detach();
    }

    /// Puts what `read` gives in the page.
    fn show(
        &mut self,
        address: SharedString,
        read: impl Future<Output = Read> + Send + 'static,
        view: EntityId,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let svg = cx.svg_renderer();
        let read = cx.background_executor().spawn(async move {
            let image = read.await.and_then(|image| decode(image, svg));
            image.map_err(|e| ImageCacheError::Asset(e.to_string().into()))
        });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                if let Some((_, shown)) = this.all.get_mut(&address) {
                    release(shown.replace(read), cx);
                    App::notify(cx, view);
                }
            });
        })
    }
}

/// Takes time. [`Error::Binary`] when the file is not an image.
pub fn read(
    core: &Core,
    project: ProjectId,
    file: &RelPath,
    svg: SvgRenderer,
) -> Result<Arc<RenderImage>, Error> {
    decode(core.image(project, file)?, svg)
}

fn decode(image: readtree_core::Image, svg: SvgRenderer) -> Result<Arc<RenderImage>, Error> {
    let format = match image.kind {
        ImageKind::Png => ImageFormat::Png,
        ImageKind::Jpeg => ImageFormat::Jpeg,
        ImageKind::Gif => ImageFormat::Gif,
        ImageKind::Webp => ImageFormat::Webp,
        ImageKind::Svg => ImageFormat::Svg,
    };
    let image = Image::from_bytes(format, image.bytes).to_image_data(svg);
    image.map_err(|_| Error::DamagedImage)
}

/// The image of a tab.
pub struct Picture(Arc<RenderImage>);

impl Picture {
    pub fn new(image: Arc<RenderImage>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            // GPUI keeps a copy of what it drew.
            cx.on_release(|this: &mut Self, cx| cx.drop_image(this.0.clone(), None))
                .detach();
            Self(image)
        })
    }

    /// All of it, in the middle, at its own size or smaller.
    pub fn view(&self, name: String) -> impl IntoElement + use<> {
        let image = img(self.0.clone())
            // A GIF only moves with one.
            .id("image")
            .test_support()
            .flex_none()
            .max_w_full()
            .max_h_full();
        // GPUI does not tell a screen reader about the image itself.
        div()
            .id("picture")
            .test_support()
            .role(Role::Image)
            .aria_label(name)
            .flex()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .p_6()
            .child(image)
    }
}

fn release(shown: Shown, cx: &mut App) {
    if let Some(Ok(image)) = shown {
        cx.drop_image(image, None);
    }
}
