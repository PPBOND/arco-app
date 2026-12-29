//! Tests of the pictures read on request, driven by the frames the host would send.

use arco_proto::{
    ContentBlock, ItemKind, ThreadEvent,
    rpc::{ErrorCode, WorkspaceFileResult},
};
use serde_json::{Value, json};

use super::*;
use crate::session::tests::{event, find, reply, rpc_error, sent, snapshot, viewing};

const THREAD: &str = "fake:a";
const CWD: Option<&str> = Some("/work");

/// A message with an image for each of `images`, after its text.
fn message(id: &str, ordinal: u64, images: &[&str]) -> Item {
    let text = ContentBlock::Text { text: "See".into() };
    let images = images.iter().map(|data| ContentBlock::Image {
        mime_type: "image/png".into(),
        data: Some((*data).into()),
        uri: None,
    });
    Item {
        id: id.into(),
        ordinal,
        ts: None,
        turn_id: None,
        kind: ItemKind::UserMessage {
            content: std::iter::once(text).chain(images).collect(),
            from: None,
        },
    }
}

fn image_of(item_id: &str, index: usize) -> PictureKey {
    PictureKey::Item {
        item_id: item_id.into(),
        index,
    }
}

fn file(path: &str) -> PictureKey {
    PictureKey::Project(path.into())
}

/// The host's answer: a picture, or a smaller copy of one.
fn content(data: &str, reduced: bool) -> FilePreviewContent {
    FilePreviewContent::Image {
        mime_type: "image/jpeg".into(),
        base64: data.into(),
        full_size: reduced.then_some((4000, 3000)),
    }
}

fn read(data: &str, reduced: bool) -> Result<Reply, Failure> {
    Ok(Reply::Image(Box::new(content(data, reduced))))
}

fn read_file(size_bytes: u64, content: FilePreviewContent) -> Result<Reply, Failure> {
    Ok(Reply::File(Box::new(WorkspaceFileResult {
        path: "a.png".into(),
        resolved_path: "a.png".into(),
        size_bytes,
        content,
        review: None,
    })))
}

fn load(session: &mut Session, in_view: &[PictureKey]) -> Vec<(u64, String, Value)> {
    session.load_pictures(THREAD, CWD, in_view);
    sent(session)
}

/// Reloads the open conversation with `items`.
fn reload(session: &mut Session, items: Vec<Item>) {
    session.reopen_thread();
    let (id, _) = find(&sent(session), "threads.open");
    let page = snapshot(THREAD, items, 9, false);
    reply(session, id, Ok(Reply::ThreadOpen(Box::new(page))));
}

fn data<'a>(session: &'a Session, key: &PictureKey) -> Option<&'a str> {
    match session.thread.as_ref().unwrap().picture(key)? {
        ChatPicture::Ready { data, .. } => Some(data),
        _ => None,
    }
}

fn viewed<'a>(session: &'a Session, key: &PictureKey) -> Option<&'a str> {
    match session.thread.as_ref().unwrap().viewed_picture(key)? {
        ChatPicture::Ready { data, .. } => Some(data),
        _ => None,
    }
}

#[test]
fn project_pictures_are_read_small_and_a_few_at_a_time() {
    let mut session = viewing(THREAD, Vec::new(), 1);
    let files: Vec<_> = (0..6).map(|n| file(&format!("build/{n}.png"))).collect();
    session.load_pictures(THREAD, Some("/elsewhere"), &files);
    assert!(
        sent(&mut session).is_empty(),
        "the paths belong to another folder"
    );
    assert!(load(&mut session, &[file("../outside.png"), file("notes.txt")]).is_empty());

    let requests = load(&mut session, &files);
    assert_eq!(requests.len(), READS);
    assert_eq!(requests[0].1, "workspace.readFile");
    assert_eq!(
        requests[0].2,
        json!({"cwd": "/work", "path": "build/0.png", "edge": media::THUMB_SIDE})
    );
    assert!(!session.wants_pictures(&files), "all reads are taken");
    reply(
        &mut session,
        requests[0].0,
        read_file(3, content("AAAA", false)),
    );
    assert_eq!(data(&session, &files[0]), Some("AAAA"));
    assert!(session.files.preview.is_none());
    assert_eq!(load(&mut session, &files).len(), 1);

    // A host that cannot scale them refuses large files.
    let refused = FilePreviewContent::Unsupported {
        reason: "too large".into(),
    };
    reply(
        &mut session,
        requests[1].0,
        read_file(5 << 20, refused.clone()),
    );
    reply(&mut session, requests[2].0, read_file(9, refused));
    let thread = session.thread.as_ref().unwrap();
    assert!(matches!(
        thread.picture(&files[1]),
        Some(ChatPicture::TooLarge)
    ));
    assert!(matches!(
        thread.picture(&files[2]),
        Some(ChatPicture::Missing)
    ));

    session.open_thread("fake:b");
    reply(
        &mut session,
        requests[3].0,
        read_file(3, content("AAAA", false)),
    );
    assert!(
        session
            .thread
            .as_ref()
            .unwrap()
            .picture(&files[3])
            .is_none()
    );
}

#[test]
fn an_image_that_a_page_left_out_is_read_by_its_place_in_the_item() {
    let mut session = viewing(THREAD, vec![message("m", 7, &["", "QQ==", ""])], 1);
    let images = [image_of("m", 0), image_of("m", 1), image_of("m", 2)];
    let requests = load(&mut session, &images);
    // The second one is in the page.
    let places: Vec<_> = requests
        .iter()
        .map(|(_, method, params)| (method.as_str(), params["index"].as_u64().unwrap()))
        .collect();
    assert_eq!(places, [("threads.readImage", 1), ("threads.readImage", 3)]);
    assert_eq!(
        requests[0].2,
        json!({"threadId": THREAD, "ordinal": 7, "index": 1, "edge": media::THUMB_SIDE})
    );
    reply(&mut session, requests[1].0, read("Qg==", true));
    assert_eq!(data(&session, &images[2]), Some("Qg=="));
    assert!(load(&mut session, &[image_of("gone", 0), image_of("m", 9)]).is_empty());
}

#[test]
fn copies_outlive_a_reload_while_their_items_stay_the_same() {
    let items = vec![message("same", 1, &[""]), message("changed", 2, &[""])];
    let mut session = viewing(THREAD, items.clone(), 1);
    let in_view = [image_of("same", 0), image_of("changed", 0), file("a.png")];
    let requests = load(&mut session, &in_view);
    reply(&mut session, requests[0].0, read("AAAA", true));
    reply(&mut session, requests[1].0, read("BBBB", true));
    reply(
        &mut session,
        requests[2].0,
        read_file(3, content("CCCC", true)),
    );

    let mut after = items;
    after[1].ts = Some(5);
    reload(&mut session, after.clone());
    assert_eq!(data(&session, &in_view[0]), Some("AAAA"));
    assert_eq!(data(&session, &in_view[1]), None);
    // The file may have changed. Its copy stays on screen until the new one is here.
    let requests = load(&mut session, &in_view);
    assert_eq!(requests.len(), 2);
    assert_eq!(data(&session, &in_view[2]), Some("CCCC"));
    let id = |session: &Session| match session.thread.as_ref().unwrap().picture(&in_view[2]) {
        Some(ChatPicture::Ready { id, .. }) => *id,
        other => panic!("{other:?}"),
    };
    let shown = id(&session);
    reply(
        &mut session,
        requests[1].0,
        read_file(3, content("CCCC", true)),
    );
    assert_eq!(id(&session), shown, "the same data is not decoded again");
    reply(&mut session, requests[0].0, read("DDDD", true));

    // The same holds for a single item that an event replaces.
    after[0].ts = Some(6);
    for item in after.clone() {
        event(
            &mut session,
            THREAD,
            9 + item.ordinal,
            ThreadEvent::ItemUpdated { item },
        );
    }
    assert_eq!(data(&session, &in_view[0]), None);
    assert_eq!(data(&session, &in_view[1]), Some("DDDD"));
}

#[test]
fn a_lost_read_is_asked_for_again_and_a_failed_one_is_not() {
    let items = vec![message("m", 1, &["", ""])];
    let mut session = viewing(THREAD, items.clone(), 1);
    let images = [image_of("m", 0), image_of("m", 1)];
    let requests = load(&mut session, &images);
    reply(&mut session, requests[0].0, Err(Failure::Disconnected));
    assert!(
        session
            .thread
            .as_ref()
            .unwrap()
            .picture(&images[0])
            .is_none()
    );
    reply(
        &mut session,
        requests[1].0,
        Err(rpc_error(ErrorCode::NotFound)),
    );
    assert_eq!(load(&mut session, &images).len(), 1);
    reload(&mut session, items);
    assert_eq!(
        load(&mut session, &images).len(),
        1,
        "a new page is another try"
    );
}

#[test]
fn a_file_that_comes_back_into_view_is_read_again_after_a_while() {
    let mut session = viewing(THREAD, Vec::new(), 1);
    let (a, b) = (file("a.png"), file("b.png"));
    for key in [&a, &b] {
        let requests = load(&mut session, std::slice::from_ref(key));
        reply(
            &mut session,
            requests[0].0,
            read_file(3, content("AAAA", true)),
        );
    }
    assert!(!session.wants_pictures(&[a.clone(), b.clone()]));
    let Some(earlier) = Instant::now().checked_sub(2 * FRESH) else {
        return;
    };
    let pictures = &mut session.thread.as_mut().unwrap().pictures;
    for copy in pictures.copies.values_mut() {
        copy.read_at = earlier;
    }
    // `b` never left.
    let requests = load(&mut session, &[a.clone(), b]);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].2["path"], "a.png");
}

#[test]
fn the_viewer_shows_the_copy_until_the_whole_picture_is_here() {
    let items = vec![message("m", 4, &["", ""])];
    let mut session = viewing(THREAD, items.clone(), 1);
    let (reduced, whole) = (image_of("m", 0), image_of("m", 1));
    let requests = load(&mut session, &[reduced.clone(), whole.clone()]);
    reply(&mut session, requests[0].0, read("AAAA", true));
    reply(&mut session, requests[1].0, read("BBBB", false));

    session.view_picture(whole.clone());
    assert!(
        sent(&mut session).is_empty(),
        "the copy is the picture itself"
    );
    assert_eq!(viewed(&session, &whole), Some("BBBB"));

    session.view_picture(reduced.clone());
    let requests = sent(&mut session);
    assert_eq!(
        requests[0].2,
        json!({"threadId": THREAD, "ordinal": 4, "index": 1, "edge": media::FULL_SIDE})
    );
    assert_eq!(viewed(&session, &reduced), Some("AAAA"));
    // A lost connection reads it again with the next page.
    reply(&mut session, requests[0].0, Err(Failure::Disconnected));
    reload(&mut session, items);
    let requests = sent(&mut session);
    assert_eq!(requests.len(), 1);
    reply(&mut session, requests[0].0, read("CCCC", true));
    assert_eq!(viewed(&session, &reduced), Some("CCCC"));
    assert_eq!(data(&session, &reduced), Some("AAAA"));

    session.close_picture();
    assert_eq!(viewed(&session, &reduced), Some("AAAA"));
    session.view_picture(reduced.clone());
    let requests = sent(&mut session);
    session.close_picture();
    reply(&mut session, requests[0].0, read("CCCC", true));
    assert_eq!(viewed(&session, &reduced), Some("AAAA"));
}

#[test]
fn the_oldest_copies_out_of_view_give_way() {
    let mut session = viewing(THREAD, Vec::new(), 1);
    let large = "A".repeat(3 << 20);
    let files: Vec<_> = (0..4).map(|n| file(&format!("{n}.png"))).collect();
    for key in &files {
        let requests = load(&mut session, std::slice::from_ref(key));
        reply(
            &mut session,
            requests[0].0,
            read_file(3, content(&large, false)),
        );
    }
    let kept: Vec<_> = files
        .iter()
        .map(|key| data(&session, key).is_some())
        .collect();
    assert_eq!(kept, [false, false, true, true]);
}
