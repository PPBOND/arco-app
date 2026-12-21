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
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    // An icon and its label share one hit area.
    DockTab = <View> {
        width: Fill, height: Fill
        flow: Down, spacing: 4
        align: {x: 0.5, y: 0.5}
        cursor: Hand
        show_bg: true
        draw_bg: {
            color: #00000000
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(5.0, 5.0, self.rect_size.x - 10.0, self.rect_size.y - 10.0, 7.0);
                sdf.fill(self.color);
                return sdf.result;
            }
        }
        // A single blue tint indicates selection; the whole cell accepts taps.
        // Makepad fits an icon's paths into the top left of its walk, so the walk takes the
        // icon's own shape and the tab centers it.
        icon = <Icon> {
            icon_walk: { width: 19, height: Fit }
            draw_icon: { color: (ARCO_MUTED) }
        }
        caption = <Label> {
            padding: 0, flow: Right
            draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> {font_size: 8.5} }
        }
    }

    ComposeAction = <ToolbarButton> {
        draw_icon: {
            color: (ARCO_PRIMARY_INK)
            color_hover: (ARCO_PRIMARY_INK)
            color_focus: (ARCO_PRIMARY_INK)
            color_down: (ARCO_PRIMARY_INK)
        }
        draw_bg: {
            uniform theme_primary_soft: (ARCO_PRIMARY_SOFT)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(5.0, 6.0, self.rect_size.x - 10.0, self.rect_size.y - 12.0, 7.0);
                sdf.fill(mix(self.theme_primary_soft, self.theme_primary_soft, self.down));
                return sdf.result;
            }
        }
    }

    pub MainChrome = {{MainChrome}} {
        width: Fill, height: Fill
        flow: Overlay
        top = <View> {
            width: Fill, height: 58
            padding: {left: 18,right: 10}
            spacing: 1, align: {y:0.5}
            show_bg: true
            draw_bg: {color:(ARCO_DESK)}
            computer = <View> {
                width: Fill, height: 44, cursor: Hand, spacing: 7, align: {y:0.5}
                dot = <Dot> {width: 8,height: 8}
                host = <Label> {
                    width: Fit
                    padding: 0, flow: Right
                    draw_text: {color: (ARCO_TEXT),text_style:<ConversationStrong>{font_size:11.5}}
                }
                <Icon> { icon_walk: {width: 10,height: Fit} draw_icon: {svg_file: dep("crate://self/resources/icons/down.svg"),color:(ARCO_MUTED)} }
            }
            refresh = <ToolbarButton> {
                visible: false
                draw_icon: {svg_file: dep("crate://self/resources/icons/refresh.svg")}
            }
            avatar = <ToolbarButton> {
                draw_icon: {svg_file: dep("crate://self/resources/icons/settings.svg")}
            }
            search = <ToolbarButton> {
                draw_icon: {svg_file: dep("crate://self/resources/icons/search.svg")}
            }
            plus = <ComposeAction> {
                draw_icon: {svg_file: dep("crate://self/resources/icons/nav-write.svg")}
            }
        }
        <View> {
            width: Fill,height: Fill,align:{y:1.0}
            dock = <View> {
                width: Fill,height: 64
                flow: Down, show_bg:true, draw_bg: {color:(ARCO_SURFACE)}
                <View> {width:Fill,height:0.5,show_bg:true,draw_bg:{color:(ARCO_BORDER)}}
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
    host_columns: usize,
    english: bool,
    dark: bool,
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
            let actions = if tab == Tab::Usage { 4.0 } else { 3.0 };
            let width = cx.turtle().inner_rect().size.x;
            // Keep all toolbar targets at their own width even with a long host name.
            // Budget for the wider Latin glyphs as well as Han, the dot and the chevron.
            let host_columns = ((width - 65.0 - actions * 44.0).max(0.0) / 14.5) as usize;
            let shown = Shown {
                tab,
                host_columns,
                english: arco_mobile_core::i18n::is_english(),
                dark: crate::style::is_dark(),
                host: state
                    .active
                    .as_ref()
                    .map(|active| active.record.label.clone())
                    .unwrap_or_default(),
                link: match session.map(Session::link) {
                    Some(Link::Ready) => 0x2FB26A,
                    Some(Link::Connecting { attempt: 0 }) => 0x0060E2,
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
                0x0060E2
            } else {
                crate::style::ARCO_MUTED
            });
            let view = self.view(id);
            let fill = if tab == shown.tab {
                crate::style::rgb(0xE9F1FC)
            } else {
                vec4(0., 0., 0., 0.)
            };
            view.apply_over(cx, live! { draw_bg: { color: (fill) } });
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
            crate::text::one_line(&shown.host, shown.host_columns)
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
