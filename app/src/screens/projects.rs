//! Projects the host lets this device see. Hidden projects and missing folders are left out.

use makepad_widgets::*;

use crate::state::{AppAction, AppState};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    ProjectRow = <ListRow> {
        name = <StrongText> {}
        path = <MutedText> { width: Fill, draw_text: { wrap: Ellipsis } }
        meta = <MutedText> {}
    }

    pub ProjectsScreen = {{ProjectsScreen}} {
        width: Fill, height: Fill
        flow: Down
        status = <View> {
            width: Fill, height: Fit
            padding: {left: 16, right: 16, top: 10, bottom: 6}
            text = <MutedText> { width: Fill }
        }
        list = <PortalList> {
            width: Fill, height: Fill
            All = <ListRow> {
                <StrongText> { text: "All conversations" }
                <MutedText> { text: "Newest first across projects" }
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
        if let Some(session) = scope.data.get::<AppState>().and_then(AppState::session) {
            let text = match (session.projects.is_empty(), session.info()) {
                (true, None) => "Loading projects…".to_owned(),
                (true, Some(_)) => "No projects are shared with this device yet.".to_owned(),
                (false, Some(info)) => format!("{} · Arco {}", info.hostname, info.version),
                (false, None) => String::new(),
            };
            self.label(ids!(status.text)).set_text(cx, &text);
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
                    row.draw_all(cx, &mut Scope::empty());
                    continue;
                }
                let Some(project) = projects.get(index - 1) else {
                    continue;
                };
                let row = list.item(cx, index, live_id!(Row));
                row.label(ids!(name)).set_text(cx, &project.name);
                row.label(ids!(path)).set_text(cx, &project.path);
                let meta = match project.last_root_activity_at.or(project.last_activity_at) {
                    Some(at) => format!(
                        "{} conversations · {}",
                        project.root_thread_count,
                        super::ago(at)
                    ),
                    None => format!("{} conversations", project.root_thread_count),
                };
                row.label(ids!(meta)).set_text(cx, &meta);
                row.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}
