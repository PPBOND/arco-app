//! Projects the host lets this device see. Hidden projects and missing folders are left out.

use arco_mobile_core::{proto::Project, session::Link, tr, trf};
use makepad_widgets::*;

use crate::{
    screens::hosts::rgb,
    state::{AppAction, AppState},
    style::set_label,
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    ProjectRow = <ListRow> {
        flow: Right, spacing: 12
        align: {y: 0.5}
        badge = <IconBadge> {
            draw_bg: { color: (ARCO_SURFACE_MUTED) }
            icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg"), color: (ARCO_MUTED) } }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 3
            name = <StrongText> { width: Fill, draw_text: { wrap: Ellipsis } }
            path = <MutedText> { width: Fill, draw_text: { wrap: Ellipsis, text_style: { font_size: 9.0 } } }
        }
        <View> {
            width: Fit, height: Fit
            flow: Down, spacing: 3
            align: {x: 1.0}
            count = <SmallText> { draw_text: { color: (ARCO_MUTED) } }
            when = <SmallText> {}
        }
    }

    pub ProjectsScreen = {{ProjectsScreen}} {
        width: Fill, height: Fill
        flow: Down
        status = <View> {
            width: Fill, height: Fit
            padding: {left: 22, right: 22, top: 4, bottom: 2}
            spacing: 6
            align: {y: 0.5}
            dot = <Dot> {}
            text = <MutedText> { width: Fill }
        }
        section = <SectionTitle> {}
        list = <PortalList> {
            width: Fill, height: Fill
            All = <ListRow> {
                flow: Right, spacing: 12
                align: {y: 0.5}
                <IconBadge> {
                    draw_bg: { color: (ARCO_ACCENT_SOFT) }
                    icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/chat.svg"), color: (ARCO_ACCENT) } }
                }
                <View> {
                    width: Fill, height: Fit
                    flow: Down, spacing: 3
                    title = <StrongText> {}
                    subtitle = <MutedText> { width: Fill, draw_text: { text_style: { font_size: 9.0 } } }
                }
                <Icon> {
                    icon_walk: { width: 16, height: 16 }
                    draw_icon: { svg_file: dep("crate://self/resources/icons/next.svg"), color: (ARCO_FAINT) }
                }
            }
            Row = <ProjectRow> {}
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct ProjectsScreen {
    #[deref]
    view: View,
}

impl Widget for ProjectsScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let Some(state) = scope.data.get::<AppState>() else {
            return;
        };
        let list = self.portal_list(ids!(list));
        let taps: Vec<_> = super::tapped_rows(&list, actions)
            .into_iter()
            .filter_map(|(row, _)| project_at(state, row))
            .collect();
        for project in taps {
            cx.widget_action(
                self.widget_uid(),
                &scope.path,
                AppAction::OpenProject(project),
            );
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        if let Some(state) = scope.data.get::<AppState>() {
            self.fill_status(cx, state);
        }
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let Some(session) = scope.data.get::<AppState>().and_then(AppState::session) else {
                continue;
            };
            let projects: Vec<_> = session.visible_projects().collect();
            let list = widget.as_portal_list();
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            list.set_item_range(cx, 0, projects.len() + 1);
            while let Some(index) = list.next_visible_item(cx) {
                if index == 0 {
                    let row = list.item(cx, index, live_id!(All));
                    set_label(cx, &row.label(ids!(title)), tr!("全部会话", "All conversations"));
                    set_label(
                        cx,
                        &row.label(ids!(subtitle)),
                        tr!("所有项目，最近更新的在前", "Every project, newest first"),
                    );
                    row.draw_all(cx, &mut Scope::empty());
                    continue;
                }
                let Some(project) = projects.get(index - 1) else {
                    continue;
                };
                let row = list.item(cx, index, live_id!(Row));
                fill_project(cx, &row, project);
                row.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}

impl ProjectsScreen {
    fn fill_status(&mut self, cx: &mut Cx2d, state: &AppState) {
        let Some(session) = state.session() else {
            return;
        };
        let relay = state
            .active
            .as_ref()
            .is_some_and(|active| active.record.relay.is_some());
        let (text, color) = match session.link() {
            Link::Ready => {
                let version = session
                    .info()
                    .map_or_else(String::new, |info| format!(" · Arco {}", info.version));
                let how = if relay {
                    tr!("已通过加密中继连接", "Connected through the encrypted relay")
                } else {
                    tr!("已连接", "Connected")
                };
                (format!("{how}{version}"), rgb(0x2E9A5A))
            }
            Link::Connecting { attempt: 0 } => {
                (tr!("正在连接…", "Connecting…").to_owned(), rgb(0x3366E6))
            }
            Link::Connecting { .. } => {
                (tr!("正在重新连接…", "Reconnecting…").to_owned(), rgb(0x3366E6))
            }
            Link::Offline { reason } => (
                trf!("离线：{reason}", "Offline: {reason}"),
                rgb(0xAFADA6),
            ),
            Link::Rejected => (
                tr!(
                    "电脑拒绝了这台设备，请移除后重新配对。",
                    "The computer refused this device. Remove it and pair again."
                )
                .to_owned(),
                rgb(0xD14343),
            ),
        };
        set_label(cx, &self.label(ids!(status.text)), &text);
        self.view(ids!(status.dot))
            .apply_over(cx, live! { draw_bg: { color: (color) } });
        let count = session.visible_projects().count();
        let (section, number) = if session.projects.is_empty() && session.info().is_none() {
            (tr!("正在加载项目…", "Loading projects…"), String::new())
        } else if count == 0 {
            (
                tr!(
                    "电脑还没有向这台设备共享项目",
                    "No projects are shared with this device yet"
                ),
                String::new(),
            )
        } else {
            (tr!("项目", "Projects"), count.to_string())
        };
        set_label(cx, &self.label(ids!(section.text)), section);
        set_label(cx, &self.label(ids!(section.count)), &number);
    }
}

fn fill_project(cx: &mut Cx2d, row: &WidgetRef, project: &Project) {
    set_label(cx, &row.label(ids!(name)), &project.name);
    set_label(cx, &row.label(ids!(path)), &super::tail(&project.path, 40));
    set_label(
        cx,
        &row.label(ids!(count)),
        &trf!(
            "{} 个会话",
            "{} conversations",
            project.root_thread_count
        ),
    );
    let when = project
        .last_root_activity_at
        .or(project.last_activity_at)
        .map(super::ago)
        .unwrap_or_default();
    set_label(cx, &row.label(ids!(when)), &when);
}

/// The project a list row opens: `None` for the "all conversations" row.
fn project_at(state: &AppState, row: usize) -> Option<Option<String>> {
    if row == 0 {
        return Some(None);
    }
    let session = state.session()?;
    session
        .visible_projects()
        .nth(row - 1)
        .map(|project| Some(project.path.clone()))
}
