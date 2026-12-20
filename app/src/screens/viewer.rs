//! A picture full screen, above every screen: from a message, a tool result, a draft or a file
//! preview. The pictures of one message page with the arrows. A tap anywhere or Back closes it.

use arco_mobile_core::{
    media::{self, InlineImage},
    proto::rpc::FilePreviewContent,
    session::Session,
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    images::{self, Cache as ImageCache},
    state::{AppAction, AppState, ImageKey},
    style::set_label,
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    PageButton = <Button> {
        width: 44, height: 44
        padding: 0, margin: 0
        text: ""
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 14, height: 14, margin: 0 }
        draw_icon: {
            svg_file: dep("crate://self/resources/icons/next.svg")
            color: #FFFFFF
            color_hover: #FFFFFF
            color_down: #FFFFFF
            color_focus: #FFFFFF
        }
        draw_bg: {
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, min(self.rect_size.x, self.rect_size.y) * 0.5);
                sdf.fill(mix(#FFFFFF26, #FFFFFF40, self.down));
                return sdf.result;
            }
        }
    }

    pub ImageViewer = {{ImageViewer}} {
        visible: false
        width: Fill, height: Fill
        flow: Overlay
        backdrop = <View> {
            width: Fill, height: Fill
            cursor: Default
            show_bg: true
            draw_bg: { color: #0B0B0A }
        }
        <View> {
            width: Fill, height: Fill
            align: {x: 0.5, y: 0.5}
            padding: {left: 6, right: 6, top: 60, bottom: 40}
            picture = <Image> { width: Fill, height: Fill, fit: Smallest }
        }
        missing = <View> {
            visible: false
            width: Fill, height: Fill
            align: {x: 0.5, y: 0.5}
            text = <Label> {
                padding: 0
                draw_text: { color: #FFFFFFCC, text_style: <THEME_FONT_REGULAR> { font_size: 10.5 } }
            }
        }
        pager = <View> {
            visible: false
            width: Fill, height: Fill
            align: {y: 0.5}
            padding: {left: 10, right: 10}
            previous = <PageButton> {
                draw_icon: { svg_file: dep("crate://self/resources/icons/back.svg") }
            }
            <View> { width: Fill, height: 1 }
            next = <PageButton> {}
        }
        <View> {
            width: Fill, height: Fit
            align: {y: 0.5}
            padding: {top: 12, left: 16, right: 12}
            page = <Label> {
                width: Fill
                padding: 0
                draw_text: { color: #FFFFFFCC, text_style: <THEME_FONT_REGULAR> { font_size: 10.0 } }
            }
            close = <Button> {
                width: 40, height: 40
                padding: 0, margin: 0
                text: ""
                align: {x: 0.5, y: 0.5}
                icon_walk: { width: 14, height: 14, margin: 0 }
                draw_icon: {
                    svg_file: dep("crate://self/resources/icons/close.svg")
                    color: #FFFFFF
                    color_hover: #FFFFFF
                    color_down: #FFFFFF
                    color_focus: #FFFFFF
                }
                draw_bg: {
                    fn pixel(self) -> vec4 {
                        let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                        sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, min(self.rect_size.x, self.rect_size.y) * 0.5);
                        sdf.fill(mix(#FFFFFF26, #FFFFFF40, self.down));
                        return sdf.result;
                    }
                }
            }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct ImageViewer {
    #[deref]
    view: View,
    /// The full-size texture of the picture on screen.
    #[rust]
    cache: ImageCache,
    #[rust]
    shown: Option<ImageKey>,
    /// The pictures the open message carries, for paging.
    #[rust]
    pages: usize,
}

impl Widget for ImageViewer {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        if let Event::Signal = event
            && self.cache.poll(cx)
        {
            self.redraw(cx);
        }
        let Event::Actions(actions) = event else {
            return;
        };
        let uid = self.widget_uid();
        let tapped = self
            .view(ids!(backdrop))
            .finger_up(actions)
            .is_some_and(|up| up.was_tap());
        if tapped || self.button(ids!(close)).clicked(actions) {
            cx.widget_action(uid, &scope.path, AppAction::CloseViewer);
            return;
        }
        let Some(ImageKey::Item { item_id, index }) = self.shown.clone() else {
            return;
        };
        let step = if self.button(ids!(previous)).clicked(actions) {
            index.checked_sub(1)
        } else if self.button(ids!(next)).clicked(actions) {
            Some(index + 1).filter(|next| *next < self.pages)
        } else {
            None
        };
        if let Some(index) = step {
            cx.widget_action(
                uid,
                &scope.path,
                AppAction::ViewImage(ImageKey::Item { item_id, index }),
            );
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        if let Some(state) = scope.data.get::<AppState>() {
            self.fill(cx, state);
        }
        self.view.draw_walk(cx, scope, walk)
    }
}

impl ImageViewer {
    fn fill(&mut self, cx: &mut Cx2d, state: &AppState) {
        let Some(key) = state.viewer.clone() else {
            self.release(cx);
            return;
        };
        if self.shown.as_ref() != Some(&key) {
            // One picture at a time: a full-size texture is large.
            self.cache.clear();
            self.shown = Some(key.clone());
        }
        let session = state.session();
        self.pages = match (&key, session) {
            (ImageKey::Item { item_id, .. }, Some(session)) => item_pictures(session, item_id),
            _ => 0,
        };
        let paging = self.pages > 1;
        self.view(ids!(pager)).set_visible(cx, paging);
        let page = match &key {
            ImageKey::Item { index, .. } if paging => {
                trf!("{} / {}", "{} / {}", index + 1, self.pages)
            }
            _ => String::new(),
        };
        set_label(cx, &self.label(ids!(page)), &page);
        if let ImageKey::Item { index, .. } = &key {
            self.button(ids!(previous)).set_visible(cx, *index > 0);
            self.button(ids!(next))
                .set_visible(cx, index + 1 < self.pages);
        }
        let host = state
            .active
            .as_ref()
            .map_or("", |active| active.record.id.as_str());
        let thread = session
            .and_then(|session| session.thread.as_ref())
            .map_or("", |thread| thread.id.as_str());
        let image = session.and_then(|session| source(session, &key));
        let cache_key = image.map(|image| {
            images::content_key(
                &format!("viewer/{host}/{thread}/{}", scope_of(&key)),
                image.data,
            )
        });
        let decoded = match (&cache_key, image) {
            (Some(cache_key), Some(image)) => self
                .cache
                .get(cache_key, images::FULL_SIDE, || Some(image.data)),
            _ => None,
        };
        let opening = cache_key
            .as_ref()
            .is_some_and(|cache_key| self.cache.pending(cache_key));
        let picture = self.view.image(ids!(picture));
        self.view(ids!(missing)).set_visible(cx, decoded.is_none());
        match decoded {
            Some(decoded) => picture.set_texture(cx, Some(decoded.texture)),
            None => {
                picture.set_texture(cx, None);
                let text = if opening {
                    tr!("正在打开图片…", "Opening the picture…")
                } else {
                    tr!("这张图片无法显示", "This picture cannot be shown")
                };
                set_label(cx, &self.label(ids!(missing.text)), text);
            }
        }
    }

    /// Lets the full-size texture go once the viewer is closed.
    fn release(&mut self, cx: &mut Cx) {
        if self.shown.take().is_some() {
            self.cache.clear();
            self.view.image(ids!(picture)).set_texture(cx, None);
        }
    }
}

impl ImageViewerRef {
    /// Frees the picture right away when the viewer closes: hidden, it is not drawn again.
    pub fn release(&self, cx: &mut Cx) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.release(cx);
        }
    }
}

/// Where a key's picture is, for its cache key.
fn scope_of(key: &ImageKey) -> String {
    match key {
        ImageKey::Item { item_id, index } => format!("item/{item_id}/{index}"),
        ImageKey::Draft { key, image_id } => format!("draft/{key}/{image_id}"),
        ImageKey::Preview => "preview".to_owned(),
        ImageKey::Project(path) => format!("project/{path}"),
    }
}

/// How many pictures the item carries.
fn item_pictures(session: &Session, item_id: &str) -> usize {
    session
        .thread
        .as_ref()
        .and_then(|thread| thread.timeline.as_ref())
        .and_then(|timeline| timeline.item(item_id))
        .map_or(0, |item| media::item_images(item).len())
}

/// The data of the picture a key names, while it is still there.
fn source<'a>(session: &'a Session, key: &ImageKey) -> Option<InlineImage<'a>> {
    match key {
        ImageKey::Item { item_id, index } => {
            let item = session.thread.as_ref()?.timeline.as_ref()?.item(item_id)?;
            media::item_images(item).get(*index).copied()
        }
        ImageKey::Draft { key, image_id } => {
            let image = session
                .draft(key)?
                .images
                .iter()
                .find(|image| &image.id == image_id)?;
            Some(InlineImage {
                mime_type: &image.mime_type,
                data: &image.data,
            })
        }
        ImageKey::Project(path) => match session.thread.as_ref()?.picture(path)? {
            arco_mobile_core::session::ChatPicture::Ready { data, .. } => Some(InlineImage {
                mime_type: media::image_mime(path)?,
                data,
            }),
            _ => None,
        },
        ImageKey::Preview => preview_image(session),
    }
}

/// The picture of the file preview, when the previewed file is one.
pub fn preview_image(session: &Session) -> Option<InlineImage<'_>> {
    match &session.files.preview.as_ref()?.file.as_ref()?.content {
        FilePreviewContent::Image { mime_type, base64 } => Some(InlineImage {
            mime_type,
            data: base64,
        }),
        _ => None,
    }
}
