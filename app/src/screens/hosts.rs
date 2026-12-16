//! Paired hosts: connect, remove or pair another one.

use makepad_widgets::*;

use crate::state::{AppAction, AppState};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    HostRow = <ListRow> {
        flow: Right
        align: {y: 0.5}
        spacing: 8
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 3
            label = <StrongText> {}
            origin = <MutedText> {}
            status = <MutedText> {}
        }
        remove = <IconButton> {
            draw_icon: { svg_file: dep("crate://self/resources/icons/remove.svg") }
        }
    }

    pub HostsScreen = {{HostsScreen}} {
        width: Fill, height: Fill
        flow: Down
        intro = <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 6
            padding: {left: 16, right: 16, top: 16, bottom: 12}
            <TitleText> { text: "Your Arco hosts" }
            <MutedText> {
                width: Fill
                text: "Pair this phone with Arco on your computer: open Settings > Remote access there, start a connection and create a pairing code."
            }
        }
        empty = <View> {
            visible: false
            width: Fill, height: Fit
            padding: {left: 16, right: 16, top: 8, bottom: 8}
            <MutedText> { width: Fill, text: "No hosts yet." }
        }
        list = <PortalList> {
            width: Fill, height: Fill
            Row = <HostRow> {}
        }
        <View> {
            width: Fill, height: Fit
            padding: 16
            add = <ArcoButton> { width: Fill, text: "Pair a host" }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct HostsScreen {
    #[deref]
    view: View,
}

impl Widget for HostsScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let uid = self.widget_uid();
        if self.button(ids!(add)).clicked(actions) {
            cx.widget_action(uid, &scope.path, AppAction::AddHost);
        }
        let Some(state) = scope.data.get::<AppState>() else {
            return;
        };
        let list = self.portal_list(ids!(list));
        let mut intents = Vec::new();
        for (index, item) in list.items_with_actions(actions) {
            let Some(host) = state.hosts.get(index) else {
                continue;
            };
            if item.button(ids!(remove)).clicked(actions) {
                intents.push(AppAction::AskRemoveHost(host.id.clone()));
            } else if item
                .as_view()
                .finger_up(actions)
                .is_some_and(|up| up.was_tap())
            {
                intents.push(AppAction::ConnectHost(host.id.clone()));
            }
        }
        for intent in intents {
            cx.widget_action(uid, &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        if let Some(state) = scope.data.get::<AppState>() {
            self.view(ids!(empty))
                .set_visible(cx, state.hosts.is_empty());
        }
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let Some(state) = scope.data.get::<AppState>() else {
                continue;
            };
            let list = widget.as_portal_list();
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            list.set_item_range(cx, 0, state.hosts.len());
            while let Some(index) = list.next_visible_item(cx) {
                let Some(host) = state.hosts.get(index) else {
                    continue;
                };
                let row = list.item(cx, index, live_id!(Row));
                row.label(ids!(label)).set_text(cx, &host.label);
                row.label(ids!(origin))
                    .set_text(cx, &host.origin.to_string());
                let connected = state
                    .active
                    .as_ref()
                    .is_some_and(|active| active.record.id == host.id);
                let status = match (connected, host.last_connected_at) {
                    (true, _) => "Connected".to_owned(),
                    (false, Some(at)) => format!("Last used {}", super::ago(at)),
                    (false, None) => format!("Paired {}", super::ago(host.paired_at)),
                };
                row.label(ids!(status)).set_text(cx, &status);
                row.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}
