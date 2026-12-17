//! The bottom sheet of the conversation screens, a floating card like Kettu's composer menus. It
//! lists option values, the model sheet (models, reasoning effort and every other option),
//! request choices, agents, the send modes of a running turn, the attachment sources, and the
//! menus of [`chat_actions`](super::chat_actions): a line's, the conversation's and its
//! sub-conversations. Screens with room for a few controls open it for the rest, so no entry is
//! cut off.

use arco_mobile_core::{
    options::{self, Roles},
    proto::{AuthState, ConfigOption, PermissionOptionKind, RequestBody, RequestResolution},
    session::SendMode,
    tr, trf,
};
use makepad_widgets::*;

use crate::state::{AppAction, AppState, Picker};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    SheetRowBase = <View> {
        width: Fill, height: Fit
        padding: {left: 12, right: 12, top: 10, bottom: 10}
        cursor: Hand
        show_bg: true
        draw_bg: {
            color: #00000000
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 5.0);
                sdf.fill(self.color);
                return sdf.result;
            }
        }
    }

    Segment = <Button> {
        width: Fill, height: 30
        padding: {left: 2, right: 2, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        draw_text: {
            color: (ARCO_TEXT2)
            color_hover: (ARCO_TEXT2)
            color_down: (ARCO_TEXT2)
            color_focus: (ARCO_TEXT2)
            color_disabled: (ARCO_FAINT)
            text_style: <THEME_FONT_REGULAR> { font_size: 9.0 }
        }
        draw_bg: {
            instance chosen: 0.0
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.5, 0.5, self.rect_size.x - 1.0, self.rect_size.y - 1.0, 3.5);
                sdf.fill_keep(mix(mix(#FFFFFF00, #E2E2E4, self.down), #FFFFFF, self.chosen));
                sdf.stroke(mix(#FFFFFF00, #E2E2E4, self.chosen), 1.0);
                return sdf.result;
            }
        }
    }

    pub Sheet = <View> {
        visible: false
        width: Fill, height: Fill
        flow: Overlay
        scrim = <View> {
            width: Fill, height: Fill
            cursor: Default
            show_bg: true
            draw_bg: { color: #x1F1F1F40 }
        }
        holder = <View> {
            width: Fill, height: Fill
            align: {y: 1.0}
            padding: {left: 10, right: 10, bottom: 10}
            panel = <RoundedView> {
                width: Fill, height: Fit
                flow: Down, spacing: 4
                padding: {left: 6, right: 6, top: 14, bottom: 8}
                draw_bg: {
                    color: (ARCO_SURFACE)
                    border_radius: 9.0
                    border_size: 1.0
                    border_color: (ARCO_BORDER)
                }
                title = <TitleText> { width: Fill, padding: {left: 12, right: 12, bottom: 4} }
                list = <PortalList> {
                    width: Fill, height: 300
                    Header = <View> {
                        width: Fill, height: Fit
                        padding: {left: 12, right: 12, top: 10, bottom: 4}
                        text = <ArcoText> {
                            width: Fill
                            draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 9.0 } }
                        }
                    }
                    Choice = <SheetRowBase> {
                        flow: Right, spacing: 10
                        align: {y: 0.5}
                        <View> {
                            width: Fill, height: Fit
                            flow: Down, spacing: 2
                            name = <ArcoText> {
                                width: Fill
                                draw_text: { text_style: <THEME_FONT_REGULAR> { font_size: 10.5 } }
                            }
                            detail_box = <View> {
                                width: Fill, height: Fit
                                description = <MutedText> { width: Fill, draw_text: { text_style: { font_size: 9.0 } } }
                            }
                        }
                        check = <View> {
                            width: 18, height: 18
                            align: {x: 0.5, y: 0.5}
                            <Icon> {
                                icon_walk: { width: 14, height: 14 }
                                draw_icon: { svg_file: dep("crate://self/resources/icons/check.svg"), color: (ARCO_PRIMARY) }
                            }
                        }
                    }
                    Link = <SheetRowBase> {
                        flow: Right, spacing: 8
                        align: {y: 0.5}
                        name = <ArcoText> {
                            width: Fill
                            draw_text: { text_style: <THEME_FONT_REGULAR> { font_size: 10.5 } }
                        }
                        value = <ArcoText> {
                            draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 9.5 } }
                        }
                        <Icon> {
                            icon_walk: { width: 11, height: 11 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/next.svg"), color: (ARCO_FAINT) }
                        }
                    }
                    Segments = <View> {
                        width: Fill, height: Fit
                        flow: Down, spacing: 6
                        padding: {left: 12, right: 12, top: 8, bottom: 8}
                        name = <ArcoText> {
                            width: Fill
                            draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 9.0 } }
                        }
                        <RoundedView> {
                            width: Fill, height: Fit
                            flow: Right, spacing: 2
                            padding: 3
                            draw_bg: { color: (ARCO_SUBTLE), border_radius: 5.0 }
                            seg0 = <Segment> {}
                            seg1 = <Segment> {}
                            seg2 = <Segment> {}
                            seg3 = <Segment> {}
                            seg4 = <Segment> {}
                            seg5 = <Segment> {}
                        }
                    }
                    Note = <View> {
                        width: Fill, height: Fit
                        padding: {left: 12, right: 12, top: 8, bottom: 6}
                        text = <MutedText> { width: Fill, draw_text: { text_style: { font_size: 9.0 } } }
                    }
                    Free = <View> {
                        width: Fill, height: Fit
                        padding: {left: 6, right: 6, top: 4, bottom: 8}
                        input = <Field> {}
                    }
                }
                buttons = <View> {
                    width: Fill, height: Fit
                    spacing: 10
                    padding: {left: 6, right: 6, top: 6}
                    primary = <ArcoButton> { width: Fill }
                    secondary = <QuietButton> { width: Fill, height: 48 }
                }
            }
        }
    }
}

/// Segments one row has room for. An effort option with more levels lists them instead.
pub const SEGMENTS: usize = 6;
/// Models the model sheet lists before "More models".
const SHOWN_MODELS: usize = 4;
/// The tallest the list grows before it scrolls.
const LIST_MAX: f64 = 440.0;

/// One row of the sheet and what tapping it does.
#[derive(Debug, Clone)]
pub enum SheetRow {
    Header(String),
    Choice {
        title: String,
        detail: String,
        chosen: bool,
        danger: bool,
        action: AppAction,
    },
    /// Opens another list: the title, the current value and a chevron. A value that relaxes
    /// safeguards is red.
    Link {
        title: String,
        value: String,
        danger: bool,
        action: AppAction,
    },
    Segments {
        title: String,
        segments: Vec<Segment>,
    },
    Note(String),
}

#[derive(Debug, Clone)]
pub struct Segment {
    pub label: String,
    pub chosen: bool,
    pub action: AppAction,
}

impl SheetRow {
    /// The height the row takes, for sizing the card.
    fn height(&self) -> f64 {
        match self {
            Self::Header(_) => 30.0,
            Self::Choice { detail, .. } if !detail.is_empty() => 58.0,
            Self::Choice { .. } | Self::Link { .. } => 42.0,
            Self::Segments { .. } => 72.0,
            Self::Note(text) => 30.0 + 16.0 * (text.chars().count() / 34) as f64,
        }
    }
}

/// What tapping a drawn row does.
#[derive(Debug, Clone, Default)]
pub enum SheetHit {
    #[default]
    None,
    Tap(AppAction),
    /// One action per segment.
    Segments(Vec<AppAction>),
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
            (option.name.clone(), value_rows(option, *new_thread))
        }
        Picker::Model { new_thread } => (
            tr!("模型与设置", "Model and settings").to_owned(),
            model_rows(state, *new_thread),
        ),
        Picker::Request { request_id } => request_rows(state, request_id),
        Picker::Agents => agent_rows(state),
        Picker::SendMode => send_rows(state),
        Picker::Attach { new_thread } => attach_rows(state, *new_thread),
        Picker::Chat(sheet) => super::chat_actions::sheet_rows(state, sheet),
    }
}

fn pick(new_thread: bool, option: &ConfigOption, value: &str) -> AppAction {
    AppAction::PickOption {
        new_thread,
        option_id: option.id.clone(),
        value: value.to_owned(),
    }
}

fn value_rows(option: &ConfigOption, new_thread: bool) -> Vec<SheetRow> {
    option
        .choices
        .iter()
        .map(|choice| {
            let mut detail = choice.description.clone().unwrap_or_default();
            if choice.danger {
                let warning = tr!("放宽安全限制", "Relaxes safeguards");
                detail = if detail.is_empty() {
                    warning.to_owned()
                } else {
                    format!("{warning} · {detail}")
                };
            }
            SheetRow::Choice {
                title: choice.name.clone(),
                detail,
                chosen: choice.value == option.current_value,
                danger: choice.danger,
                action: pick(new_thread, option, &choice.value),
            }
        })
        .collect()
}

/// Kettu's model menu: the first models with "More models", the reasoning effort as segments,
/// then every other option as a row that opens its values.
fn model_rows(state: &AppState, new_thread: bool) -> Vec<SheetRow> {
    let options = state.options(new_thread);
    let Roles {
        model,
        effort,
        mode,
        other,
    } = options::roles(options);
    let mut rows = Vec::new();
    if let Some(model) = model {
        rows.push(SheetRow::Header(tr!("模型", "Model").to_owned()));
        let (shown, more) = options::shown_models(model, SHOWN_MODELS);
        for choice in shown {
            let (name, qualifier) = options::split_model_name(&choice.name);
            let detail = match (qualifier, choice.description.as_deref()) {
                (Some(qualifier), _) => qualifier.to_owned(),
                (None, Some(description)) => crate::render::first_line(description).to_owned(),
                (None, None) => String::new(),
            };
            rows.push(SheetRow::Choice {
                title: name.to_owned(),
                detail,
                chosen: choice.value == model.current_value,
                danger: choice.danger,
                action: pick(new_thread, model, &choice.value),
            });
        }
        if more > 0 {
            rows.push(SheetRow::Link {
                title: tr!("更多模型", "More models").to_owned(),
                value: more.to_string(),
                danger: false,
                action: AppAction::OpenPicker(Picker::Values {
                    new_thread,
                    option_id: model.id.clone(),
                }),
            });
        }
    }
    if let Some(effort) = effort {
        let stops = options::effort_stops(effort);
        let title = tr!("推理强度", "Reasoning effort").to_owned();
        if stops.len() <= SEGMENTS && !effort.choices.iter().any(|choice| choice.danger) {
            let segments = stops
                .into_iter()
                .map(|stop| Segment {
                    chosen: stop.value == effort.current_value,
                    action: pick(new_thread, effort, stop.value),
                    label: stop.label,
                })
                .collect();
            rows.push(SheetRow::Segments { title, segments });
        } else {
            rows.push(link_row(title, effort, new_thread));
        }
    }
    let settings: Vec<&ConfigOption> = mode.into_iter().chain(other).collect();
    if !settings.is_empty() {
        rows.push(SheetRow::Header(
            tr!("其他设置", "Other settings").to_owned(),
        ));
        for option in settings {
            rows.push(link_row(option.name.clone(), option, new_thread));
        }
    }
    let note = if rows.is_empty() {
        let loading = new_thread
            && state
                .session()
                .is_some_and(|session| session.new_thread.loading);
        if loading {
            tr!("正在加载选项…", "Loading options…")
        } else {
            tr!(
                "这个智能体没有报告可以调整的设置，将使用它的默认值。",
                "The agent reports no settings to change; its defaults apply."
            )
        }
    } else if effort.is_some() {
        tr!(
            "推理强度越高，思考越久，用量也越多。回合进行中更改的设置，可能要到下一回合才生效。",
            "Higher effort thinks longer and uses more. A change during a turn may apply from the next one."
        )
    } else {
        tr!(
            "回合进行中更改的设置，可能要到下一回合才生效。",
            "A change during a turn may apply from the next one."
        )
    };
    rows.push(SheetRow::Note(note.to_owned()));
    rows
}

fn link_row(title: String, option: &ConfigOption, new_thread: bool) -> SheetRow {
    SheetRow::Link {
        title,
        value: options::current_name(option).to_owned(),
        danger: options::is_danger(option),
        action: AppAction::OpenPicker(Picker::Values {
            new_thread,
            option_id: option.id.clone(),
        }),
    }
}

fn request_rows(state: &AppState, request_id: &str) -> (String, Vec<SheetRow>) {
    let Some((title, options)) = state
        .session()
        .and_then(|session| session.thread.as_ref())
        .and_then(|thread| thread.timeline.as_ref())
        .and_then(|timeline| {
            timeline
                .pending_requests()
                .find(|request| request.request_id == request_id)
        })
        .and_then(|request| match &request.body {
            RequestBody::Permission { options } => Some((&request.title, options)),
            RequestBody::Questions { .. } => None,
        })
    else {
        return (String::new(), Vec::new());
    };
    let mut rows = Vec::new();
    for option in options {
        let parts = crate::text::plain_parts(&option.label);
        let label = if parts.len() > 1 {
            rows.extend(parts.into_iter().map(SheetRow::Header));
            crate::text::one_line(&option.label, 56)
        } else {
            option.label.clone()
        };
        let reject = matches!(
            option.kind,
            PermissionOptionKind::RejectOnce | PermissionOptionKind::RejectAlways
        );
        rows.push(SheetRow::Choice {
            title: label,
            detail: if reject {
                tr!("拒绝这个请求", "Declines the request").into()
            } else {
                String::new()
            },
            chosen: false,
            danger: reject,
            action: AppAction::Respond {
                request_id: request_id.to_owned(),
                resolution: RequestResolution::Selected {
                    option_id: option.id.clone(),
                },
            },
        });
    }
    (crate::text::one_line(title, 56), rows)
}

fn agent_rows(state: &AppState) -> (String, Vec<SheetRow>) {
    let Some(session) = state.session() else {
        return (String::new(), Vec::new());
    };
    let rows = session
        .agents
        .iter()
        .filter(|agent| agent.installed)
        .map(|agent| {
            let detail = match agent.auth.state {
                AuthState::Required => {
                    tr!("需要在电脑上登录", "Needs a sign-in on the host").to_owned()
                }
                _ => agent
                    .error
                    .clone()
                    .or_else(|| agent.version.clone())
                    .unwrap_or_default(),
            };
            SheetRow::Choice {
                title: agent.name.clone(),
                detail,
                chosen: session.new_thread.agent_id.as_deref() == Some(agent.id.as_str()),
                danger: false,
                action: AppAction::ChooseAgent(agent.id.clone()),
            }
        })
        .collect();
    (tr!("选择智能体", "Agent").to_owned(), rows)
}

fn send_rows(state: &AppState) -> (String, Vec<SheetRow>) {
    let can_steer = state.session().is_some_and(|session| session.can_steer());
    let mut rows = Vec::new();
    if can_steer {
        rows.push(SheetRow::Choice {
            title: tr!("引导：立即发送", "Steer: send now").to_owned(),
            detail: tr!(
                "插入正在进行的回合，智能体会在工作中看到它。",
                "Goes into the running turn; the agent sees it while it works."
            )
            .to_owned(),
            chosen: false,
            danger: false,
            action: AppAction::Send(SendMode::Steer),
        });
    }
    rows.push(SheetRow::Choice {
        title: tr!("加入队列", "Queue it").to_owned(),
        detail: tr!(
            "当前回合结束后再发送，可以在队列里撤回。",
            "Sends after the running turn. You can take it back from the queue."
        )
        .to_owned(),
        chosen: false,
        danger: false,
        action: AppAction::Send(SendMode::Queue),
    });
    (tr!("发送方式", "Send").to_owned(), rows)
}

fn attach_rows(state: &AppState, new_thread: bool) -> (String, Vec<SheetRow>) {
    let mut rows = vec![SheetRow::Choice {
        title: tr!("项目文件", "Project file").to_owned(),
        detail: tr!(
            "从电脑上的项目里选一个文件，以 @路径 提及。",
            "Pick a file of the project on the computer; it is mentioned as @path."
        )
        .to_owned(),
        chosen: false,
        danger: false,
        action: AppAction::AttachFile,
    }];
    if !new_thread
        && state
            .session()
            .and_then(|s| s.thread.as_ref()?.summary.as_ref()?.cwd.as_ref())
            .is_none()
    {
        rows.clear();
    }
    let images = state.phone
        && state.session().is_some_and(|session| {
            let agent = if new_thread {
                session.new_thread.agent_id.clone()
            } else {
                session
                    .thread
                    .as_ref()
                    .and_then(|thread| thread.summary.as_ref())
                    .map(|summary| summary.agent_id.clone())
            };
            agent.is_some_and(|agent| session.accepts_images(&agent))
        });
    if images {
        rows.push(SheetRow::Choice {
            title: tr!("手机里的图片", "Photo from this phone").to_owned(),
            detail: trf!(
                "从相册选择，一条消息最多 {} 张。",
                "From your photos, up to {} per message.",
                arco_mobile_core::session::MAX_IMAGES
            ),
            chosen: false,
            danger: false,
            action: AppAction::AttachImage,
        });
    }
    (tr!("添加附件", "Attach").to_owned(), rows)
}

/// Draws `rows` into the sheet's list and returns what each row does, so a tap acts on the row
/// the user saw even if the lists change before it lands.
pub fn draw_rows(cx: &mut Cx2d, widget: &WidgetRef, rows: &[SheetRow]) -> Vec<SheetHit> {
    let list = widget.as_portal_list();
    let Some(mut list) = list.borrow_mut() else {
        return Vec::new();
    };
    list.set_item_range(cx, 0, rows.len());
    while let Some(index) = list.next_visible_item(cx) {
        let Some(row) = rows.get(index) else {
            continue;
        };
        let item = match row {
            SheetRow::Header(text) => {
                let item = list.item(cx, index, live_id!(Header));
                item.label(ids!(text)).set_text(cx, text);
                item
            }
            SheetRow::Choice {
                title,
                detail,
                chosen,
                danger,
                ..
            } => {
                let item = list.item(cx, index, live_id!(Choice));
                item.label(ids!(name)).set_text(cx, title);
                item.view(ids!(detail_box))
                    .set_visible(cx, !detail.is_empty());
                item.label(ids!(description)).set_text(cx, detail);
                item.view(ids!(check)).set_visible(cx, *chosen);
                let (fill, ink) = match (*chosen, *danger) {
                    (true, true) => (rgb(0xFFF0EE), rgb(0xDC3F3A)),
                    (true, false) => (rgb(0xEEF4FD), rgb(0x1F1F1F)),
                    (false, true) => (vec4(0.0, 0.0, 0.0, 0.0), rgb(0xDC3F3A)),
                    (false, false) => (vec4(0.0, 0.0, 0.0, 0.0), rgb(0x1F1F1F)),
                };
                item.apply_over(cx, live! { draw_bg: { color: (fill) } });
                item.label(ids!(name))
                    .apply_over(cx, live! { draw_text: { color: (ink) } });
                item
            }
            SheetRow::Link {
                title,
                value,
                danger,
                ..
            } => {
                let item = list.item(cx, index, live_id!(Link));
                item.label(ids!(name)).set_text(cx, title);
                let label = item.label(ids!(value));
                label.set_text(cx, value);
                let ink = if *danger {
                    rgb(0xDC3F3A)
                } else {
                    rgb(0x6E6E6E)
                };
                label.apply_over(cx, live! { draw_text: { color: (ink) } });
                item
            }
            SheetRow::Segments { title, segments } => {
                let item = list.item(cx, index, live_id!(Segments));
                item.label(ids!(name)).set_text(cx, title);
                for (position, id) in SEGMENT_IDS.iter().enumerate() {
                    let button = item.button(id);
                    match segments.get(position) {
                        Some(segment) => {
                            button.set_visible(cx, true);
                            button.set_text(cx, &segment.label);
                            let chosen = if segment.chosen { 1.0 } else { 0.0 };
                            let ink = if segment.chosen {
                                rgb(0x1F1F1F)
                            } else {
                                rgb(0x6E6E6E)
                            };
                            button.apply_over(
                                cx,
                                live! {
                                    draw_bg: { chosen: (chosen) }
                                    draw_text: { color: (ink), color_hover: (ink), color_down: (ink), color_focus: (ink) }
                                },
                            );
                        }
                        None => button.set_visible(cx, false),
                    }
                }
                item
            }
            SheetRow::Note(text) => {
                let item = list.item(cx, index, live_id!(Note));
                item.label(ids!(text)).set_text(cx, text);
                item
            }
        };
        item.draw_all(cx, &mut Scope::empty());
    }
    rows.iter()
        .map(|row| match row {
            SheetRow::Choice { action, .. } | SheetRow::Link { action, .. } => {
                SheetHit::Tap(action.clone())
            }
            SheetRow::Segments { segments, .. } => SheetHit::Segments(
                segments
                    .iter()
                    .map(|segment| segment.action.clone())
                    .collect(),
            ),
            SheetRow::Header(_) | SheetRow::Note(_) => SheetHit::None,
        })
        .collect()
}

const SEGMENT_IDS: [&[LiveId]; SEGMENTS] = [
    ids!(seg0),
    ids!(seg1),
    ids!(seg2),
    ids!(seg3),
    ids!(seg4),
    ids!(seg5),
];

/// The actions of the rows and segments tapped in this batch, as they were drawn.
pub fn tapped_hits(list: &PortalListRef, actions: &Actions, hits: &[SheetHit]) -> Vec<AppAction> {
    let mut intents = Vec::new();
    for (row, item) in list.items_with_actions(actions) {
        match hits.get(row) {
            Some(SheetHit::Tap(action))
                if item
                    .as_view()
                    .finger_up(actions)
                    .is_some_and(|up| up.was_tap()) =>
            {
                intents.push(action.clone());
            }
            Some(SheetHit::Segments(segments)) => {
                for (position, id) in SEGMENT_IDS.iter().enumerate() {
                    if item.button(id).clicked(actions)
                        && let Some(action) = segments.get(position)
                    {
                        intents.push(action.clone());
                    }
                }
            }
            _ => {}
        }
    }
    intents
}

/// Sizes the sheet's list to its rows, up to [`LIST_MAX`].
pub fn fit_list(cx: &mut Cx, sheet: &ViewRef, rows: &[SheetRow]) {
    let height: f64 = rows
        .iter()
        .map(SheetRow::height)
        .sum::<f64>()
        .clamp(42.0, LIST_MAX);
    sheet
        .portal_list(ids!(list))
        .apply_over(cx, live! { height: (height) });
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

fn rgb(hex: u32) -> Vec4 {
    crate::screens::hosts::rgb(hex)
}

#[cfg(test)]
mod tests {
    use super::*;
    use arco_mobile_core::proto::{ConfigCategory, ConfigChoice};

    fn option(id: &str, category: ConfigCategory, current: &str, values: &[&str]) -> ConfigOption {
        ConfigOption {
            id: id.into(),
            name: id.into(),
            description: None,
            category,
            current_value: current.into(),
            choices: values
                .iter()
                .map(|value| ConfigChoice {
                    value: (*value).into(),
                    name: (*value).into(),
                    description: None,
                    group: None,
                    danger: *value == "full",
                })
                .collect(),
        }
    }

    fn state_with(options: Vec<ConfigOption>) -> AppState {
        let mut session = arco_mobile_core::session::Session::new("device");
        session.new_thread.options = Some(arco_mobile_core::proto::rpc::AgentOptionsResult {
            options,
            commands: Vec::new(),
            needs_session: false,
        });
        let record = arco_mobile_core::hosts::HostRecord {
            id: "host".into(),
            origin: arco_mobile_core::pairing::HostOrigin::parse("https://desk.example.test")
                .unwrap(),
            relay: None,
            label: "desk".into(),
            device_name: "Phone".into(),
            device_id: "d".repeat(32),
            paired_at: 1,
            last_connected_at: None,
        };
        AppState {
            active: Some(crate::state::Active { record, session }),
            picker: Some(Picker::Model { new_thread: true }),
            ..Default::default()
        }
    }

    #[test]
    fn the_model_sheet_reaches_every_model_level_and_option() {
        let state = state_with(vec![
            option(
                "model",
                ConfigCategory::Model,
                "f",
                &["a", "b", "c", "d", "e", "f"],
            ),
            option(
                "effort",
                ConfigCategory::ThoughtLevel,
                "high",
                &["low", "medium", "high"],
            ),
            option("sandbox", ConfigCategory::Mode, "full", &["read", "full"]),
            option(
                "speed",
                ConfigCategory::Other,
                "standard",
                &["standard", "fast"],
            ),
        ]);
        let (_, rows) = picker_rows(&state);
        let models: Vec<_> = rows
            .iter()
            .filter_map(|row| match row {
                SheetRow::Choice { title, chosen, .. } => Some((title.as_str(), *chosen)),
                _ => None,
            })
            .collect();
        assert_eq!(
            models,
            [("a", false), ("b", false), ("c", false), ("f", true)]
        );
        assert!(rows.iter().any(|row| matches!(row,
            SheetRow::Link { value, action: AppAction::OpenPicker(Picker::Values { option_id, new_thread: true }), .. }
                if option_id == "model" && value == "2")));
        let segments = rows
            .iter()
            .find_map(|row| match row {
                SheetRow::Segments { segments, .. } => Some(segments),
                _ => None,
            })
            .unwrap();
        let labels: Vec<_> = segments
            .iter()
            .map(|segment| (segment.label.as_str(), segment.chosen))
            .collect();
        assert_eq!(labels, [("Low", false), ("Medium", false), ("High", true)]);
        assert!(
            matches!(&segments[0].action, AppAction::PickOption { option_id, value, .. }
            if option_id == "effort" && value == "low")
        );
        let links: Vec<_> = rows
            .iter()
            .filter_map(|row| match row {
                SheetRow::Link {
                    title,
                    value,
                    danger,
                    ..
                } => Some((title.as_str(), value.as_str(), *danger)),
                _ => None,
            })
            .collect();
        assert_eq!(
            links[1..],
            [("sandbox", "full", true), ("speed", "standard", false)]
        );
        assert!(matches!(rows.last(), Some(SheetRow::Note(_))));
    }

    #[test]
    fn an_agent_without_options_says_so() {
        let state = state_with(Vec::new());
        let (_, rows) = picker_rows(&state);
        assert!(matches!(&rows[..], [SheetRow::Note(text)] if text.contains("默认值")));
    }
}
