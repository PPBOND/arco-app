//! The sizes of a conversation's text. One of these files is linked as `arco_text`, and the
//! templates of the messages multiply their type sizes by its scale. Makepad links whole files,
//! hence one for each size.

use makepad_widgets::*;

mod large;
mod larger;
mod normal;
mod small;
mod smaller;

const LINKS: [LiveId; crate::prefs::TEXT_SIZES] = [
    live_id!(arco_text_small),
    live_id!(arco_text_smaller),
    live_id!(arco_text_normal),
    live_id!(arco_text_large),
    live_id!(arco_text_larger),
];

pub fn live_design(cx: &mut Cx) {
    small::live_design(cx);
    smaller::live_design(cx);
    normal::live_design(cx);
    large::live_design(cx);
    larger::live_design(cx);
    link(cx, crate::prefs::Prefs::default().text_size);
}

/// Makes `size` the one the templates have once they are expanded again.
pub fn link(cx: &mut Cx, size: usize) {
    cx.link(live_id!(arco_text), LINKS[size]);
}
