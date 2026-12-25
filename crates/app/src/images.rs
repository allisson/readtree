//! The images of one document (docs/spec.md, D4). They are read when they come to the screen.

use gpui::{
    App, Context, EntityId, Image, ImageCacheError, ImageFormat, RenderImage, SharedString,
};
use readtree_core::{Changes, Core, ImageKind, ProjectId, RelPath};
use std::collections::HashMap;
use std::sync::Arc;

/// Empty while the image is still being read.
type Shown = Option<Result<Arc<RenderImage>, ImageCacheError>>;

/// shortcut: every image that was on the screen stays in memory until its tab closes. Let go of the
/// ones far from the page if a document with many large ones ever takes too much.
pub struct Images {
    core: Arc<Core>,
    project: ProjectId,
    document: RelPath,
    /// By the address in the document.
    all: HashMap<SharedString, (Option<RelPath>, Shown)>,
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
        }
    }

    /// The image at `address`. `view` is drawn again when it comes.
    pub fn get(&mut self, address: &SharedString, view: EntityId, cx: &mut Context<Self>) -> Shown {
        if let Some((_, shown)) = self.all.get(address) {
            return shown.clone();
        }
        // Remote ones come here too, and nothing asks for them.
        let file = self.document.follow(address).ok().map(|(file, _)| file);
        let shown = match &file {
            Some(file) => {
                self.read(address.clone(), file.clone(), view, cx);
                None
            }
            None => Some(Err(ImageCacheError::Asset("not in the project".into()))),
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

    fn read(
        &mut self,
        address: SharedString,
        file: RelPath,
        view: EntityId,
        cx: &mut Context<Self>,
    ) {
        let (core, project, svg) = (self.core.clone(), self.project, cx.svg_renderer());
        let read = cx.background_executor().spawn(async move {
            let image = core
                .image(project, &file)
                .map_err(|e| ImageCacheError::Asset(e.to_string().into()))?;
            let format = match image.kind {
                ImageKind::Png => ImageFormat::Png,
                ImageKind::Jpeg => ImageFormat::Jpeg,
                ImageKind::Gif => ImageFormat::Gif,
                ImageKind::Webp => ImageFormat::Webp,
                ImageKind::Svg => ImageFormat::Svg,
            };
            let image = Image::from_bytes(format, image.bytes).to_image_data(svg);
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
        .detach();
    }
}

fn release(shown: Shown, cx: &mut App) {
    if let Some(Ok(image)) = shown {
        cx.drop_image(image, None);
    }
}
