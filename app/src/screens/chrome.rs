//! Shared navigation, with a host switcher and a full-width bottom tab bar.
use arco_mobile_core::{
    session::{Link, Session},
    tr,
};
use makepad_widgets::*;

use crate::{
    state::{AppAction, AppState, Tab},
    style::set_label,
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    // An icon and its label share one hit area.
    DockTab = <View> {
        width: Fill, height: Fill
        flow: Down, spacing: 3
        align: {x: 0.5, y: 0.5}
        cursor: Hand
        // A single blue tint indicates selection; the whole cell accepts taps.
        // Makepad fits an icon's paths into the top left of its walk, so the walk takes the
        // icon's own shape and the tab centers it.
        icon = <Icon> {
            icon_walk: { width: 22, height: Fit }
            draw_icon: { color: (ARCO_MUTED) }
        }
        caption = <Label> {
            padding: 0, flow: Right
            draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> {font_size: 8.3} }
        }
    }

    pub MainChrome = {{MainChrome}} {
        width: Fill, height: Fill
        flow: Overlay
        top = <View> {
            width: Fill, height: 58
            padding: {left: 18,right: 10}
            spacing: 4, align: {y:0.5}
            show_bg: true
            draw_bg: {color:(ARCO_DESK)}
            computer = <View> {
                width: Fit, height: 44, cursor: Hand, spacing: 7, align: {y:0.5}
                dot = <Dot> {width: 8,height: 8}
                host = <Label> {
                    padding: 0, flow: Right
                    draw_text: {color: (ARCO_TEXT),text_style:<THEME_FONT_BOLD>{font_size:11.5}}
                }
                <Icon> { icon_walk: {width: 10,height: Fit} draw_icon: {svg_file: dep("crate://self/resources/icons/down.svg"),color:(ARCO_MUTED)} }
            }
            <View> { width: Fill, height: 1 }
            refresh = <GlassButton> {
                visible:false, icon_walk: {width: 18,height:Fit}
                draw_icon: { svg_file: dep("crate://self/resources/icons/refresh.svg"),color:(ARCO_PRIMARY) }
            }
            avatar = <GlassButton> {
                icon_walk: {width:21,height:Fit}
                draw_icon: {svg_file: dep("crate://self/resources/icons/nav-profile.svg"),color:(ARCO_PRIMARY)}
            }
            search = <GlassButton> {
                icon_walk: {width:19,height:Fit}
                draw_icon: {svg_file: dep("crate://self/resources/icons/search.svg"),color:(ARCO_PRIMARY)}
            }
            plus = <GlassButton> {
                icon_walk: { width:21,height:Fit }
                draw_icon: {svg_file: dep("crate://self/resources/icons/nav-write.svg"),color:(ARCO_PRIMARY)}
            }
        }
        <View> {
            width: Fill,height: Fill,align:{y:1.0}
            dock = <View> {
                width: Fill,height: 64
                flow: Down, show_bg:true, draw_bg: {color:#FAFAFCFC}
                <View> {width:Fill,height:0.5,show_bg:true,draw_bg:{color:#D9D9DF}}
                <View> {
                    width:Fill,height:Fill,padding:{left:4,right:4,bottom:2}
                    sessions = <DockTab> {
                        icon = {draw_icon: {svg_file: dep("crate://self/resources/icons/nav-chats.svg")}}
                    }
                    projects = <DockTab> {
                        icon = {draw_icon: {svg_file: dep("crate://self/resources/icons/folder.svg")}}
                    }
                    archived = <DockTab> {
                        icon = {draw_icon: {svg_file: dep("crate://self/resources/icons/nav-archive.svg")}}
                    }
                    usage = <DockTab> {
                        icon = {icon_walk:{width:19,height:Fit},draw_icon: {svg_file: dep("crate://self/resources/icons/nav-stats.svg")}}
                    }
                }
            }
        }
    }
}

/// The dock's tabs, in order, and their views.
const TAB_IDS: [(Tab, &[LiveId]); 4] = [
    (Tab::Sessions, ids!(sessions)),
    (Tab::Projects, ids!(projects)),
    (Tab::Archived, ids!(archived)),
    (Tab::Usage, ids!(usage)),
];

/// What the frame shows, so nothing is set again while it stays the same.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    tab: Tab,
    host: String,
    /// The color of the connection's dot.
    link: u32,

    refresh: Option<bool>,
}

#[derive(Live, LiveHook, Widget)]
pub struct MainChrome {
    #[deref]
    view: View,
    #[rust]
    shown: Option<Shown>,
}

impl Widget for MainChrome {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let tapped = |view: ViewRef| view.finger_up(actions).is_some_and(|up| up.was_tap());
        let mut intents = Vec::new();
        for (tab, id) in TAB_IDS {
            if tapped(self.view(id)) {
                intents.push(AppAction::Tab(tab));
            }
        }
        if self.button(ids!(plus)).clicked(actions) {
            intents.push(AppAction::NewSession);
        }
        if tapped(self.view(ids!(computer))) {
            intents.push(AppAction::OpenHosts);
        }
        if self.button(ids!(avatar)).clicked(actions) {
            intents.push(AppAction::Work(WorkAction::OpenSettings));
        }
        if self.button(ids!(search)).clicked(actions) {
            intents.push(AppAction::Work(WorkAction::OpenSearch(None)));
        }
        if self.button(ids!(refresh)).clicked(actions) {
            intents.push(AppAction::Work(WorkAction::RefreshUsage));
        }
        for intent in intents {
            cx.widget_action(self.widget_uid(), &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        if let Some(state) = scope.data.get::<AppState>()
            && let Some(tab) = state.tab()
        {
            let session = state.session();
            let shown = Shown {
                tab,
                host: state
                    .active
                    .as_ref()
                    .map(|active| active.record.label.clone())
                    .unwrap_or_default(),
                link: match session.map(Session::link) {
                    Some(Link::Ready) => 0x2FB26A,
                    Some(Link::Connecting { attempt: 0 }) => 0x007AFF,
                    Some(Link::Connecting { .. }) => 0xF2581B,
                    _ => 0x9A9A9A,
                },

                refresh: (tab == Tab::Usage)
                    .then(|| state.is_ready() && !session.is_some_and(Session::refreshing_agents)),
            };
            if self.shown.as_ref() != Some(&shown) {
                self.fill(cx, &shown);
                self.shown = Some(shown);
            }
        }
        self.view.draw_walk(cx, scope, walk)
    }
}

impl MainChrome {
    fn fill(&mut self, cx: &mut Cx, shown: &Shown) {
        for (tab, id) in TAB_IDS {
            let ink = crate::style::rgb(if tab == shown.tab {
                0x007AFF
            } else {
                crate::style::ARCO_MUTED
            });
            let view = self.view(id);
            let title = match tab {
                Tab::Sessions => tr!("会话", "Chats"),
                Tab::Projects => tr!("项目", "Projects"),
                Tab::Archived => tr!("归档", "Archive"),
                Tab::Usage => tr!("用量", "Usage"),
            };
            let caption = view.label(ids!(caption));
            set_label(cx, &caption, title);
            caption.apply_over(cx, live! { draw_text:{color:(ink)} });

            view.widget(ids!(icon))
                .apply_over(cx, live! { draw_icon: { color: (ink) } });
        }
        let host = if shown.host.is_empty() {
            tr!("电脑", "Computer").to_owned()
        } else {
            crate::text::one_line(&shown.host, if shown.refresh.is_some() { 9 } else { 14 })
        };
        set_label(cx, &self.label(ids!(host)), &host);
        let dot = crate::style::rgb(shown.link);
        self.view(ids!(dot))
            .apply_over(cx, live! { draw_bg: { color: (dot) } });
        let refresh = self.button(ids!(refresh));
        refresh.set_visible(cx, shown.refresh.is_some());
        refresh.set_enabled(cx, shown.refresh == Some(true));
        self.redraw(cx);
    }
}
