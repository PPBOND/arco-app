//! The frame of a computer's pages: which computer it is and the page's tools on top, and at the
//! bottom a floating tab bar beside the button that starts a conversation.
use arco_mobile_core::{
    session::{Link, Session},
    tr,
};
use makepad_widgets::*;

use crate::{
    state::{AppAction, AppState, Tab},
    style::{self, set_label},
    workbench::WorkAction,
};

/// The height of the bar on top, which the page starts under.
pub const TOP_BAR: f64 = 52.0;

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::screens::threads::*;

    // A symbol over its name. The tab on screen has the filled symbol in the accent color on a
    // soft capsule; the whole cell takes the tap.
    BarTab = <View> {
        width: Fill, height: Fill
        flow: Down, spacing: 1
        align: {x: 0.5, y: 0.5}
        cursor: Hand
        show_bg: true
        draw_bg: {
            instance chosen: 0.0
            uniform glow: (ARCO_GLASS_ON)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.rect_size.y * 0.25);
                sdf.fill(vec4(self.glow.xyz, self.glow.w * self.chosen));
                return sdf.result;
            }
        }
        off = <View> {
            width: Fit, height: Fit
            off_icon = <Symbol> { icon_walk: { width: 27, height: 27 }, draw_icon: { color: (ARCO_TEXT2) } }
        }
        on = <View> {
            visible: false
            width: Fit, height: Fit
            on_icon = <Symbol> { icon_walk: { width: 27, height: 27 }, draw_icon: { color: (ARCO_PRIMARY) } }
        }
        caption = <Label> {
            padding: 0, flow: Right
            draw_text: { color: (ARCO_TEXT2), text_style: <ArcoStrong> { font_size: 7.9 } }
        }
    }

    // The glass capsule that holds the tabs, with its shadow inside its own rectangle.
    pub GlassBar = <View> {
        show_bg: true
        draw_bg: {
            uniform glass: (ARCO_GLASS)
            uniform rim: (ARCO_GLASS_RIM)
            uniform shadow: (ARCO_SHADOW)
            fn pixel(self) -> vec4 {
                let size = self.rect_size;
                let p = self.pos * size;
                let shade = Sdf2d::viewport(p);
                shade.box(6.0, 8.0, size.x - 12.0, size.y - 13.0, (size.y - 13.0) * 0.25);
                let fall = clamp(1.0 - shade.shape / 6.0, 0.0, 1.0);
                let sdf = Sdf2d::viewport(p);
                sdf.clear(vec4(0.0, 0.0, 0.0, self.shadow.w * fall * fall));
                sdf.box(5.0, 5.0, size.x - 10.0, size.y - 10.0, (size.y - 10.0) * 0.25);
                sdf.fill_keep(self.glass);
                sdf.stroke(self.rim, 0.35);
                return sdf.result;
            }
        }
    }

    pub MainChrome = {{MainChrome}} {
        width: Fill, height: Fill
        flow: Overlay
        top = <View> {
            width: Fill, height: 52
            padding: {left: 11, right: 10}
            spacing: 4, align: {y: 0.5}
            show_bg: true
            draw_bg: { color: (ARCO_DESK) }
            // The computer, and the way to another one.
            computer = <GlassBar> {
                width: Fit, height: 50
                padding: {left: 19, right: 16}
                spacing: 8, align: {y: 0.5}
                cursor: Hand
                dot = <Dot> {}
                host = <Label> {
                    width: Fit
                    padding: 0, flow: Right
                    draw_text: { color: (ARCO_TEXT), text_style: <ArcoStrong> { font_size: (ARCO_SIZE_PILL) } }
                }
                <Symbol> {
                    icon_walk: { width: 13, height: 13 }
                    draw_icon: { svg_file: dep("crate://self/resources/icons/down.svg"), color: (ARCO_MUTED) }
                }
            }
            <View> { width: Fill, height: 1 }
            refresh = <GlassButton> {
                visible: false
                draw_icon: { svg_file: dep("crate://self/resources/icons/refresh.svg") }
            }
            search = <GlassButton> {
                draw_icon: { svg_file: dep("crate://self/resources/icons/search.svg") }
            }
            settings = <GlassButton> {
                draw_icon: { svg_file: dep("crate://self/resources/icons/settings.svg") }
            }
        }
        dock = <View> {
            width: Fill, height: Fill
            flow: Overlay
            align: {y: 1.0}
            <BottomFade> {}
            <View> {
                width: Fill, height: Fit
                padding: {left: 11, right: 11, bottom: 7}
                spacing: 1
                align: {y: 0.5}
                <GlassBar> {
                    width: Fill, height: 72
                    padding: 9
                    chats = <BarTab> {
                        off = { off_icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/tab-chats.svg") } } }
                        on = { on_icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/tab-chats-on.svg") } } }
                    }
                    projects = <BarTab> {
                        off = { off_icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/tab-projects.svg") } } }
                        on = { on_icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/tab-projects-on.svg") } } }
                    }
                    workflows = <BarTab> {
                        off = { off_icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/tab-workflows.svg") } } }
                        on = { on_icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/tab-workflows-on.svg") } } }
                    }
                    usage = <BarTab> {
                        off = { off_icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/tab-usage.svg") } } }
                        on = { on_icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/tab-usage-on.svg") } } }
                    }
                }
                compose = <ComposeButton> { width: 72, height: 72 }
            }
        }
    }
}

/// The tabs of the bar, in order, and their views.
const TABS: [(Tab, &[LiveId]); 4] = [
    (Tab::Sessions, ids!(chats)),
    (Tab::Projects, ids!(projects)),
    (Tab::Workflows, ids!(workflows)),
    (Tab::Usage, ids!(usage)),
];

/// What the frame shows, so nothing is set again while it stays the same.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    tab: Tab,
    host: String,
    /// Columns of the computer's name that fit beside the tools.
    host_columns: usize,
    english: bool,
    dark: bool,
    /// The color of the connection's dot.
    link: u32,
    refresh: Option<bool>,
    /// The bar of [`crate::screens::select`] is in the place of the tabs.
    selecting: bool,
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
        for (tab, id) in TABS {
            if tapped(self.view(id)) {
                intents.push(AppAction::Tab(tab));
            }
        }
        if self.button(ids!(compose)).clicked(actions) {
            // On the workflows' page the button starts one of them.
            let workflows = scope
                .data
                .get::<AppState>()
                .is_some_and(|state| state.tab() == Some(Tab::Workflows));
            intents.push(if workflows {
                AppAction::Work(WorkAction::NewWorkflow)
            } else {
                AppAction::NewSession
            });
        }
        if tapped(self.view(ids!(computer))) {
            intents.push(AppAction::OpenHosts);
        }
        if self.button(ids!(settings)).clicked(actions) {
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
            // Beside the name: the bar's padding, two tools with their gaps, and in the capsule
            // its padding, the dot and the chevron.
            let room = cx.turtle().inner_rect().size.x - 21.0 - 100.0 - 72.0;
            let shown = Shown {
                tab,
                host_columns: crate::text::columns(room, 11.25).max(6),
                english: arco_mobile_core::i18n::is_english(),
                dark: style::is_dark(),
                host: state
                    .active
                    .as_ref()
                    .map(|active| active.record.label.clone())
                    .unwrap_or_default(),
                link: match session.map(Session::link) {
                    Some(Link::Ready) => style::GREEN,
                    Some(Link::Connecting { attempt: 0 }) => style::BLUE,
                    Some(Link::Connecting { .. }) => style::ORANGE,
                    _ => style::GRAY,
                },
                refresh: (tab == Tab::Usage)
                    .then(|| state.is_ready() && !session.is_some_and(Session::refreshing_agents)),
                selecting: state.work.selection.is_some(),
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
        for (tab, id) in TABS {
            let view = self.view(id);
            let chosen = tab == shown.tab;
            let amount = f64::from(chosen);
            view.apply_over(cx, live! { draw_bg: { chosen: (amount) } });
            view.view(ids!(off)).set_visible(cx, !chosen);
            view.view(ids!(on)).set_visible(cx, chosen);
            let title = match tab {
                Tab::Sessions => tr!("会话", "Chats"),
                Tab::Projects => tr!("项目", "Projects"),
                Tab::Workflows => tr!("工作流", "Workflows"),
                Tab::Usage => tr!("用量", "Usage"),
            };
            let caption = view.label(ids!(caption));
            set_label(cx, &caption, title);
            let ink = style::rgb(if chosen { style::BLUE } else { style::TEXT2 });
            caption.apply_over(cx, live! { draw_text: { color: (ink) } });
        }
        self.view(ids!(dock)).set_visible(cx, !shown.selecting);
        let host = if shown.host.is_empty() {
            tr!("电脑", "Computer").to_owned()
        } else {
            crate::text::one_line(&shown.host, shown.host_columns)
        };
        set_label(cx, &self.label(ids!(host)), &host);
        let dot = style::rgb(shown.link);
        self.view(ids!(dot))
            .apply_over(cx, live! { draw_bg: { color: (dot) } });
        // The usage page reads the limits again where the others search.
        let refresh = self.button(ids!(refresh));
        refresh.set_visible(cx, shown.refresh.is_some());
        refresh.set_enabled(cx, shown.refresh == Some(true));
        self.button(ids!(search))
            .set_visible(cx, shown.refresh.is_none());
        self.redraw(cx);
    }
}
