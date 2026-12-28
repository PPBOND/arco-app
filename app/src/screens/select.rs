//! Choosing several conversations of a list, to archive, pin or delete them together. The bar takes
//! the place of the tab bar; the rows of the list carry a circle instead of the agent's mark, see
//! [`crate::screens::threads::show_pick`].

use arco_mobile_core::{tr, trf};
use makepad_widgets::*;

use crate::{
    state::{AppAction, AppState},
    style::{self, set_label},
    workbench::{Bulk, WorkAction},
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::screens::chrome::*;
    use crate::screens::threads::*;

    BulkButton = <View> {
        width: 58, height: Fill
        flow: Down, spacing: 1
        align: {x: 0.5, y: 0.5}
        cursor: Hand
        icon = <Symbol> { icon_walk: { width: 25, height: 25 }, draw_icon: { color: (ARCO_TEXT2) } }
        caption = <Label> {
            padding: 0
            draw_text: { color: (ARCO_TEXT2), text_style: <ArcoStrong> { font_size: 7.9 } }
        }
    }

    pub SelectBar = {{SelectBar}} {
        visible: false
        width: Fill, height: Fill
        flow: Overlay
        align: {y: 1.0}
        <BottomFade> {}
        <View> {
            width: Fill, height: Fit
            padding: {left: 11, right: 11, bottom: 7}
            <GlassBar> {
                width: Fill, height: 72
                padding: {left: 12, right: 14, top: 9, bottom: 9}
                align: {y: 0.5}
                cancel = <PlainIconButton> {
                    width: 46, height: 46
                    draw_icon: { svg_file: dep("crate://self/resources/icons/close.svg") }
                }
                count = <LineText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_PILL) } } }
                archive = <BulkButton> {
                    icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/archive.svg") } }
                }
                pin = <BulkButton> {
                    icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/pin.svg") } }
                }
                remove = <BulkButton> {
                    icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/remove.svg"), color: (ARCO_DANGER) } }
                    caption = { draw_text: { color: (ARCO_DANGER) } }
                }
            }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct SelectBar {
    #[deref]
    view: View,
}

impl Widget for SelectBar {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let mut intents = Vec::new();
        if self.button(ids!(cancel)).clicked(actions) {
            intents.push(WorkAction::EndSelection);
        }
        for (id, bulk) in [
            (ids!(archive), Bulk::Archive),
            (ids!(pin), Bulk::Pin),
            (ids!(remove), Bulk::Delete),
        ] {
            let up = self.view(id).finger_up(actions);
            if up.is_some_and(|up| up.was_tap()) {
                intents.push(WorkAction::ActOnSelected(bulk));
            }
        }
        for intent in intents {
            cx.widget_action(self.widget_uid(), &scope.path, AppAction::Work(intent));
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        if let Some(state) = scope.data.get::<AppState>()
            && let Some(selection) = &state.work.selection
        {
            let count = selection.len();
            set_label(
                cx,
                &self.label(ids!(count)),
                &trf!("已选 {count} 个", "{count} selected"),
            );
            let pinned = crate::workbench::all_pinned(state);
            for (id, name) in [
                (ids!(archive.caption), tr!("归档", "Archive")),
                (
                    ids!(pin.caption),
                    if pinned {
                        tr!("取消置顶", "Unpin")
                    } else {
                        tr!("置顶", "Pin")
                    },
                ),
                (ids!(remove.caption), tr!("删除", "Delete")),
            ] {
                set_label(cx, &self.label(id), name);
            }
            let symbol = if pinned {
                live_id!(unpin)
            } else {
                live_id!(pin)
            };
            let ink = style::rgb(style::TEXT2);
            style::set_symbol(cx, &self.widget(ids!(pin.icon)), symbol, ink);
        }
        self.view.draw_walk(cx, scope, walk)
    }
}
