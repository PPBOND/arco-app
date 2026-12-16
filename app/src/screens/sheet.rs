//! The bottom sheet that lists every option value, option, request choice or agent. Screens with
//! room for a few chips or buttons open it for the rest, so no entry is cut off.

use arco_mobile_core::{
    proto::{AuthState, PermissionOptionKind, RequestBody, RequestResolution},
    tr,
};
use makepad_widgets::*;

use crate::state::{AppAction, AppState, Picker};

/// One row of the sheet and what tapping it does.
#[derive(Debug, Clone)]
pub struct SheetRow {
    pub title: String,
    pub detail: String,
    pub action: AppAction,
}

/// The sheet's title and rows for the picker that is open.
pub fn picker_rows(state: &AppState) -> (String, Vec<SheetRow>) {
    let Some(picker) = state.picker.as_ref() else {
        return (String::new(), Vec::new());
    };
    match picker {
        Picker::Values {
            new_thread,
            option_id,
        } => {
            let Some(option) = state
                .options(*new_thread)
                .iter()
                .find(|option| &option.id == option_id)
            else {
                return (String::new(), Vec::new());
            };
            let rows = option
                .choices
                .iter()
                .map(|choice| {
                    let current = if choice.value == option.current_value {
                        "✓ "
                    } else {
                        ""
                    };
                    let danger = if choice.danger {
                        tr!("（放宽安全限制）", " (relaxes safeguards)")
                    } else {
                        ""
                    };
                    SheetRow {
                        title: format!("{current}{}{danger}", choice.name),
                        detail: choice.description.clone().unwrap_or_default(),
                        action: AppAction::PickOption {
                            new_thread: *new_thread,
                            option_id: option.id.clone(),
                            value: choice.value.clone(),
                        },
                    }
                })
                .collect();
            (option.name.clone(), rows)
        }
        Picker::Options { new_thread } => {
            let rows = state
                .options(*new_thread)
                .iter()
                .map(|option| SheetRow {
                    title: option_label(option),
                    detail: option.description.clone().unwrap_or_default(),
                    action: AppAction::OpenPicker(Picker::Values {
                        new_thread: *new_thread,
                        option_id: option.id.clone(),
                    }),
                })
                .collect();
            (tr!("全部选项", "Options").to_owned(), rows)
        }
        Picker::Request { request_id } => {
            let Some((title, options)) = state
                .session()
                .and_then(|session| session.thread.as_ref())
                .and_then(|thread| thread.timeline.as_ref())
                .and_then(|timeline| {
                    timeline
                        .pending_requests()
                        .find(|request| &request.request_id == request_id)
                })
                .and_then(|request| match &request.body {
                    RequestBody::Permission { options } => Some((&request.title, options)),
                    RequestBody::Questions { .. } => None,
                })
            else {
                return (String::new(), Vec::new());
            };
            let rows = options
                .iter()
                .map(|option| {
                    let reject = matches!(
                        option.kind,
                        PermissionOptionKind::RejectOnce | PermissionOptionKind::RejectAlways
                    );
                    SheetRow {
                        title: option.label.clone(),
                        detail: if reject {
                            tr!("拒绝这个请求", "Declines the request").into()
                        } else {
                            String::new()
                        },
                        action: AppAction::Respond {
                            request_id: request_id.clone(),
                            resolution: RequestResolution::Selected {
                                option_id: option.id.clone(),
                            },
                        },
                    }
                })
                .collect();
            (title.clone(), rows)
        }
        Picker::Agents => {
            let Some(session) = state.session() else {
                return (String::new(), Vec::new());
            };
            let rows = session
                .agents
                .iter()
                .filter(|agent| agent.installed)
                .map(|agent| {
                    let chosen = session.new_thread.agent_id.as_deref() == Some(agent.id.as_str());
                    let detail = match agent.auth.state {
                        AuthState::Required => {
                            tr!("需要在电脑上登录", "Needs a sign-in on the host").to_owned()
                        }
                        _ => agent.error.clone().unwrap_or_default(),
                    };
                    SheetRow {
                        title: format!("{}{}", if chosen { "✓ " } else { "" }, agent.name),
                        detail,
                        action: AppAction::ChooseAgent(agent.id.clone()),
                    }
                })
                .collect();
            (tr!("选择智能体", "Agent").to_owned(), rows)
        }
    }
}

/// "Name: value" for an option chip or row.
pub fn option_label(option: &arco_mobile_core::proto::ConfigOption) -> String {
    let value = option
        .choices
        .iter()
        .find(|choice| choice.value == option.current_value)
        .map_or(option.current_value.as_str(), |choice| choice.name.as_str());
    format!("{}: {value}", option.name)
}

/// Draws `rows` into the sheet's list and returns the actions in row order, so a tap acts on
/// the row the user saw even if the lists change before it lands.
pub fn draw_rows(cx: &mut Cx2d, widget: &WidgetRef, rows: &[SheetRow]) -> Vec<AppAction> {
    let list = widget.as_portal_list();
    let Some(mut list) = list.borrow_mut() else {
        return Vec::new();
    };
    list.set_item_range(cx, 0, rows.len());
    while let Some(index) = list.next_visible_item(cx) {
        let Some(row) = rows.get(index) else {
            continue;
        };
        let item = list.item(cx, index, live_id!(Choice));
        item.label(ids!(name)).set_text(cx, &row.title);
        item.label(ids!(description)).set_text(cx, &row.detail);
        item.draw_all(cx, &mut Scope::empty());
    }
    rows.iter().map(|row| row.action.clone()).collect()
}

/// Whether a request on screen still waits for an answer, for closing its sheets.
pub fn request_pending(state: &AppState, request_id: &str) -> bool {
    state
        .session()
        .and_then(|session| session.thread.as_ref())
        .and_then(|thread| thread.timeline.as_ref())
        .is_some_and(|timeline| {
            timeline
                .pending_requests()
                .any(|request| request.request_id == request_id)
        })
}
