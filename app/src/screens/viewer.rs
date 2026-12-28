//! A picture full screen, above every screen: from a message, a tool result, a draft or a file
//! preview. The pictures of one message page with a swipe or the arrows. A tap anywhere or Back
//! closes it.

use arco_mobile_core::{
    media::{self, InlineImage},
    proto::rpc::FilePreviewContent,
    session::{ChatPicture, Session},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    images::{self, Cache as ImageCache},
    services::{self, Take},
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
        spacing: 0, text: ""
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 22, height: 22, margin: 0 }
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
                // Seen on a white picture as well as on the black around it.
                sdf.fill(mix(#x48484ACC, #x6C6C70CC, self.down));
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
                draw_text: { color: #FFFFFFCC, text_style: <ConversationBody> { font_size: 10.5 } }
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
            spacing: 10
            padding: {top: 12, left: 16, right: 12}
            page = <Label> {
                width: Fill
                padding: 0
                draw_text: { color: #FFFFFFCC, text_style: <ConversationBody> { font_size: 10.0 } }
            }
            save = <PageButton> {
                visible: false
                draw_icon: { svg_file: dep("crate://self/resources/icons/download.svg") }
            }
            share = <PageButton> {
                visible: false
                draw_icon: { svg_file: dep("crate://self/resources/icons/share.svg") }
            }
            close = <Button> {
                width: 44, height: 44
                padding: 0, margin: 0
                spacing: 0, text: ""
                align: {x: 0.5, y: 0.5}
                icon_walk: { width: 22, height: 22, margin: 0 }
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

/// What the picture leaves free around it: the padding of its parent in the design above.
const MARGINS: Vec2d = Vec2d { x: 12.0, y: 100.0 };

#[derive(Clone, Copy, Debug, PartialEq)]
enum Turn {
    Back,
    Forward,
}

/// The page a finger that moved by `way` turns to. The pictures follow it: to the left is on.
fn page_turn(way: Vec2d) -> Option<Turn> {
    const REACH: f64 = 40.0;
    if way.x.abs() < REACH || way.x.abs() < way.y.abs() * 1.5 {
        None
    } else if way.x < 0.0 {
        Some(Turn::Forward)
    } else {
        Some(Turn::Back)
    }
}

/// The largest size with the proportions of `picture` that `room` takes whole.
fn fitted(picture: Vec2d, room: Vec2d) -> Vec2d {
    let scale = (room.x / picture.x.max(1.0)).min(room.y / picture.y.max(1.0));
    picture * scale.max(0.0)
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
    /// The size the picture is laid out at.
    #[rust]
    fitted: Vec2d,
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
        let released = self.view(ids!(backdrop)).finger_up(actions);
        let tapped = released.as_ref().is_some_and(|up| up.was_tap());
        let turn = released.and_then(|up| page_turn(up.abs - up.abs_start));
        if tapped || self.button(ids!(close)).clicked(actions) {
            cx.widget_action(uid, &scope.path, AppAction::CloseViewer);
            return;
        }
        for (button, how) in [(ids!(save), Take::Save), (ids!(share), Take::Share)] {
            if self.button(button).clicked(actions)
                && let Some(key) = self.shown.clone()
            {
                cx.widget_action(uid, &scope.path, AppAction::TakePicture { key, how });
            }
        }
        let Some(ImageKey::Item { item_id, index }) = self.shown.clone() else {
            return;
        };
        let step = if self.button(ids!(previous)).clicked(actions) || turn == Some(Turn::Back) {
            index.checked_sub(1)
        } else if self.button(ids!(next)).clicked(actions) || turn == Some(Turn::Forward) {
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
            self.place(cx, walk);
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
        let requested = session.and_then(|session| requested(session, &key));
        let mut opening = matches!(requested, Some(Requested { reading: true, .. }));
        let sources = match (requested, session) {
            (Some(requested), _) => [requested.whole, requested.copy],
            (None, session) => [session.and_then(|session| source(session, &key)), None],
        };
        // The small copy is on screen until the whole picture is here and decoded.
        let mut decoded = None;
        for image in sources.into_iter().flatten() {
            let cache_key =
                images::content_key(&format!("viewer/{host}/{thread}/{}", scope_of(&key)), image);
            decoded = self
                .cache
                .get(&cache_key, images::FULL_SIDE, || Some(image));
            opening |= self.cache.pending(&cache_key);
            if decoded.is_some() {
                break;
            }
        }
        let picture = self.view.image(ids!(picture));
        self.view(ids!(missing)).set_visible(cx, decoded.is_none());
        let takes = decoded.is_some() && services::offered().exchange;
        self.button(ids!(save)).set_visible(cx, takes);
        self.button(ids!(share)).set_visible(cx, takes);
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

    /// Gives the picture the size it is shown at. One that fills its parent instead would keep to
    /// the top left corner.
    fn place(&mut self, cx: &mut Cx2d, walk: Walk) {
        let picture = self.view.image(ids!(picture));
        let Some((width, height)) = picture.size_in_pixels(cx) else {
            return;
        };
        let room = cx.peek_walk_turtle(walk).size - MARGINS;
        let size = fitted(dvec2(width as f64, height as f64), room);
        if size != self.fitted {
            self.fitted = size;
            picture.apply_over(cx, live! { width: (size.x), height: (size.y) });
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

/// The data of the picture a key names, when the phone has it all.
fn source<'a>(session: &'a Session, key: &ImageKey) -> Option<&'a str> {
    match key {
        ImageKey::Item { item_id, index } => {
            let item = session.thread.as_ref()?.timeline.as_ref()?.item(item_id)?;
            let image = *media::item_images(item).get(*index)?;
            Some(image.data).filter(|data| !data.is_empty())
        }
        ImageKey::Draft { key, image_id } => {
            let images = &session.draft(key)?.images;
            let image = images.iter().find(|image| &image.id == image_id)?;
            Some(&image.data)
        }
        ImageKey::Project(_) => None,
        ImageKey::Preview => preview_image(session).map(|image| image.data),
    }
}

/// A picture that the host sends on request.
struct Requested<'a> {
    whole: Option<&'a str>,
    copy: Option<&'a str>,
    reading: bool,
}

fn requested<'a>(session: &'a Session, key: &ImageKey) -> Option<Requested<'a>> {
    if source(session, key).is_some() {
        return None;
    }
    let picture = key.picture()?;
    let thread = session.thread.as_ref()?;
    let data = |picture: Option<&'a ChatPicture>| match picture {
        Some(ChatPicture::Ready { data, .. }) => Some(&**data),
        _ => None,
    };
    let viewed = thread.viewed_picture(&picture);
    Some(Requested {
        whole: data(viewed),
        copy: data(thread.picture(&picture)),
        reading: matches!(viewed, Some(ChatPicture::Loading)),
    })
}

/// All the data of the picture a key names, as soon as it is on the phone.
pub fn whole<'a>(session: &'a Session, key: &ImageKey) -> Option<&'a str> {
    source(session, key).or_else(|| requested(session, key)?.whole)
}

/// The picture of the file preview, when the previewed file is one.
pub fn preview_image(session: &Session) -> Option<InlineImage<'_>> {
    match &session.files.preview.as_ref()?.file.as_ref()?.content {
        FilePreviewContent::Image { mime_type, base64, .. } => Some(InlineImage {
            mime_type,
            data: base64,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_keeps_its_proportions_and_fits() {
        let room = dvec2(400.0, 800.0);
        assert_eq!(fitted(dvec2(1000.0, 4000.0), room), dvec2(200.0, 800.0));
        assert_eq!(fitted(dvec2(2000.0, 1000.0), room), dvec2(400.0, 200.0));
        assert_eq!(fitted(dvec2(100.0, 100.0), room), dvec2(400.0, 400.0));
        assert_eq!(fitted(dvec2(100.0, 100.0), dvec2(-12.0, 0.0)), dvec2(0.0, 0.0));
    }

    #[test]
    fn a_sideways_swipe_turns_the_page() {
        assert_eq!(page_turn(dvec2(-120.0, 20.0)), Some(Turn::Forward));
        assert_eq!(page_turn(dvec2(90.0, -30.0)), Some(Turn::Back));
        assert_eq!(page_turn(dvec2(12.0, 0.0)), None);
        assert_eq!(page_turn(dvec2(-60.0, 200.0)), None);
    }
}
