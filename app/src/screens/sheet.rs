//! The bottom sheet of the conversation screens, Kettu's floating composer menu: a white card
//! with 20dp corners and a soft shadow over a light scrim, 12 units from the screen's edges. It
//! lists option values, the model sheet (the first models, the reasoning effort and short
//! selects as segments, every other option as a row, and a line about the choice), request
//! choices, agents with their plan limits, the send modes of a running turn, the attachment
//! sources, and the menus of [`chat_actions`](super::chat_actions): a line's, the
//! conversation's and its sub-conversations. Screens with room for a few controls open it for
//! the rest, so no entry is cut off.

use arco_mobile_core::{
    options::{self, Roles},
    proto::{
        AuthState, ConfigOption, PermissionOptionKind, RequestBody, RequestResolution, SlashCommand,
    },
    session::SendMode,
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    kit::prompt_input,
    state::{AppAction, AppState, Picker},
    style::{self, rgb},
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    // A row of the menu: transparent, with 12dp corners, and Kettu's 6% fill while pressed.
    SheetRowBase = <View> {
        width: Fill, height: Fit
        padding: {left: 12, right: 12, top: 10, bottom: 10}
        cursor: Hand
        show_bg: true
        draw_bg: {
            color: #00000000
            instance hover: 0.0
            instance down: 0.0
            uniform press: (ARCO_PRESS)
            uniform radius: (ARCO_RADIUS_ROW)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.radius);
                sdf.fill(mix(self.color, self.press, self.down));
                return sdf.result;
            }
        }
        animator: {
            hover = {
                default: off
                off = { from: {all: Forward {duration: 0.0}}, apply: { draw_bg: { hover: 0.0 } } }
                on = { from: {all: Forward {duration: 0.0}}, apply: { draw_bg: { hover: 1.0 } } }
            }
            down = {
                default: off
                off = { from: {all: Forward {duration: 0.14}}, apply: { draw_bg: { down: 0.0 } } }
                on = { from: {all: Forward {duration: 0.0}}, apply: { draw_bg: { down: 1.0 } } }
            }
        }
    }

    // The title of a row and, muted under it, what it means.
    RowText = <View> {
        width: Fill, height: Fit
        flow: Down, spacing: 1
        name = <Label> {
            width: Fill
            padding: 0
            draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_ROW) } }
        }
        detail_box = <View> {
            width: Fill, height: Fit
            description = <Label> {
                width: Fill
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_META), line_spacing: 1.3 } }
            }
        }
    }

    // Kettu's blue check of the chosen row.
    RowCheck = <View> {
        width: 16, height: Fit
        align: {x: 0.5, y: 0.5}
        <Icon> {
            icon_walk: { width: 13, height: 10 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/check.svg"), color: (ARCO_PRIMARY) }
        }
    }

    // One stop of a segmented control. The chosen one is Kettu's raised white thumb: 9dp
    // corners, a hairline and a soft shadow, all inside its own rectangle.
    Segment = <Button> {
        width: Fill, height: 32
        padding: {left: 4, right: 4, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        draw_text: {
            color: (ARCO_TEXT2)
            color_hover: (ARCO_TEXT2)
            color_down: (ARCO_TEXT2)
            color_focus: (ARCO_TEXT2)
            color_disabled: (ARCO_FAINT)
            text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_SECTION) }
        }
        draw_bg: {
            instance chosen: 0.0
            uniform theme_hairline_soft: (ARCO_HAIRLINE_SOFT)
            uniform theme_raised: (ARCO_RAISED)
            uniform theme_hover: (ARCO_HOVER)
            fn pixel(self) -> vec4 {
                let size = self.rect_size;
                let p = self.pos * size;
                let shade = Sdf2d::viewport(p);
                shade.box(0.5, 1.0, size.x - 1.0, size.y - 1.5, 4.5);
                let k = clamp(1.0 - shade.shape * 0.8, 0.0, 1.0) * self.chosen;
                let sdf = Sdf2d::viewport(p);
                sdf.clear(vec4(0.0, 0.0, 0.0, 0.08 * k * k));
                sdf.box(0.5, 0.5, size.x - 1.0, size.y - 1.5, 4.5);
                sdf.fill_keep(mix(mix(#FFFFFF00, self.theme_hover, self.down), self.theme_raised, self.chosen));
                sdf.stroke(mix(#00000000, self.theme_hairline_soft, self.chosen), 0.4);
                return sdf.result;
            }
        }
    }

    // Kettu's action row: a 34-unit tile with the icon, the title and a line about it.
    ActionRow = <SheetRowBase> {
        flow: Right, spacing: 12
        align: {y: 0.5}
        tile = <RoundedView> {
            width: 34, height: 34
            align: {x: 0.5, y: 0.5}
            draw_bg: { color: (ARCO_SUBTLE), border_radius: 5.0 }
            icon = <Icon> {
                icon_walk: { width: 18, height: 18 }
                draw_icon: { color: (ARCO_ICON) }
            }
        }
        <RowText> {
            name = { draw_text: { text_style: <THEME_FONT_BOLD> { font_size: (ARCO_SIZE_ROW) } } }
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
            draw_bg: { color: (ARCO_SCRIM_MENU) }
        }
        holder = <View> {
            width: Fill, height: Fill
            align: {y: 1.0}
            padding: {left: 2, right: 2, bottom: 2}
            // The card sits 10 units inside the panel; its soft shadow fills that band, so one
            // quad draws both. With the holder's 2 units the card is 12 from the screen's edges.
            panel = <View> {
                width: Fill, height: Fit
                flow: Down
                padding: {left: 16, right: 16, top: 16, bottom: 16}
                show_bg: true
                draw_bg: {
                    color: (ARCO_SURFACE)
                    uniform radius: (ARCO_RADIUS_MENU)
                    uniform rim: (ARCO_HAIRLINE)
                    fn pixel(self) -> vec4 {
                        let size = self.rect_size;
                        let p = self.pos * size;
                        let shade = Sdf2d::viewport(p);
                        shade.box(10.0, 13.0, size.x - 20.0, size.y - 20.0, self.radius);
                        let k = clamp(1.0 - shade.shape / 10.0, 0.0, 1.0);
                        let sdf = Sdf2d::viewport(p);
                        sdf.clear(vec4(0.0, 0.0, 0.0, 0.11 * k * k));
                        sdf.box(10.0, 10.0, size.x - 20.0, size.y - 20.0, self.radius);
                        sdf.fill_keep(self.color);
                        sdf.stroke(self.rim, 0.4);
                        return sdf.result;
                    }
                }
                // Kettu's menus open with a small muted heading, or none.
                title_box = <View> {
                    width: Fill, height: Fit
                    padding: {left: 12, right: 12, top: 6, bottom: 6}
                    title = <Label> {
                        width: Fill
                        padding: 0
                        draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_SECTION) } }
                    }
                }
                list = <PortalList> {
                    width: Fill, height: 300
                    Header = <View> {
                        width: Fill, height: Fit
                        padding: {left: 12, right: 12, top: 10, bottom: 4}
                        text = <Label> {
                            width: Fill
                            padding: 0
                            draw_text: { color: (ARCO_FAINT), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_TAG) } }
                        }
                    }
                    Choice = <SheetRowBase> {
                        flow: Right, spacing: 10
                        align: {y: 0.5}
                        <RowText> {}
                        check = <RowCheck> {}
                    }
                    // Kettu's model row: a mark, the name with the check right after it, and
                    // the model's qualifier or description under it.
                    Model = <SheetRowBase> {
                        height: Fit { min: 46 }
                        flow: Right, spacing: 10
                        align: {y: 0.5}
                        padding: {left: 12, right: 12, top: 7, bottom: 7}
                        <View> {
                            width: 20, height: Fit
                            align: {x: 0.5}
                            <Icon> {
                                icon_walk: { width: 16, height: 16 }
                                draw_icon: { svg_file: dep("crate://self/resources/icons/spark.svg"), color: (ARCO_TEXT2) }
                            }
                        }
                        <View> {
                            width: Fill, height: Fit
                            flow: Down, spacing: 1
                            <View> {
                                width: Fill, height: Fit
                                spacing: 4
                                align: {y: 0.5}
                                name = <Label> {
                                    padding: 0
                                    draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_BOLD> { font_size: (ARCO_SIZE_ROW) } }
                                }
                                check = <View> {
                                    width: Fit, height: Fit
                                    <Icon> {
                                        icon_walk: { width: 12, height: 9 }
                                        draw_icon: { svg_file: dep("crate://self/resources/icons/check.svg"), color: (ARCO_PRIMARY) }
                                    }
                                }
                            }
                            detail_box = <View> {
                                width: Fill, height: Fit
                                description = <Label> {
                                    width: Fill
                                    padding: 0
                                    draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_META), line_spacing: 1.3 } }
                                }
                            }
                        }
                    }
                    // Another list: Kettu's "More models", or an option with its value.
                    Link = <SheetRowBase> {
                        flow: Right, spacing: 8
                        align: {y: 0.5}
                        name = <Label> {
                            width: Fill
                            padding: 0
                            draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_ROW) } }
                        }
                        value = <Label> {
                            padding: 0
                            draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_META) } }
                        }
                        <Icon> {
                            icon_walk: { width: 7, height: 12 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/next.svg"), color: (ARCO_FAINT) }
                        }
                    }
                    // Kettu's segmented control: the option's name, then a soft track with the
                    // chosen stop raised.
                    Segments = <View> {
                        width: Fill, height: Fit
                        flow: Down, spacing: 6
                        padding: {left: 12, right: 12, top: 8, bottom: 6}
                        name = <Label> {
                            width: Fill
                            padding: 0
                            draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_META) } }
                        }
                        <RoundedView> {
                            width: Fill, height: Fit
                            flow: Right
                            padding: 2
                            draw_bg: { color: (ARCO_SUBTLE), border_radius: 5.5 }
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
                        text = <Label> {
                            width: Fill
                            padding: 0
                            draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_META), line_spacing: 1.3 } }
                        }
                    }
                    // Kettu's footer line: a hairline, then one muted line about the choice.
                    Footer = <View> {
                        width: Fill, height: Fit
                        flow: Down
                        padding: {top: 4}
                        <Hairline> {}
                        <View> {
                            width: Fill, height: Fit
                            padding: {left: 12, right: 12, top: 9, bottom: 5}
                            text = <Label> {
                                width: Fill
                                padding: 0
                                draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_META), line_spacing: 1.3 } }
                            }
                        }
                    }
                    Divider = <View> {
                        width: Fill, height: Fit
                        padding: {top: 4, bottom: 4}
                        <Hairline> {}
                    }
                    ActionFile = <ActionRow> {
                        tile = { icon = {
                            icon_walk: { width: 13, height: 18 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/file.svg") }
                        } }
                    }
                    ActionPhoto = <ActionRow> {
                        tile = { icon = {
                            icon_walk: { width: 18, height: 16 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/image.svg") }
                        } }
                    }
                    ActionSteer = <ActionRow> {
                        tile = {
                            draw_bg: { color: (ARCO_PRIMARY_SOFT) }
                            icon = {
                                icon_walk: { width: 13, height: 16 }
                                draw_icon: { svg_file: dep("crate://self/resources/icons/bolt.svg"), color: (ARCO_PRIMARY_INK) }
                            }
                        }
                    }
                    ActionQueue = <ActionRow> {
                        tile = { icon = {
                            icon_walk: { width: 16, height: 12 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/queue.svg") }
                        } }
                    }
                    ActionCommand = <ActionRow> {
                        tile = { icon = {
                            icon_walk: { width: 11, height: 18 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/slash.svg") }
                        } }
                    }
                    // An agent: its name and version, and Kettu's tag when a plan limit is
                    // nearly or wholly used.
                    Agent = <SheetRowBase> {
                        flow: Right, spacing: 10
                        align: {y: 0.5}
                        <RowText> {}
                        tag_box = <View> {
                            visible: false
                            width: Fit, height: Fit
                            tag = <Label> {
                                padding: 0
                                draw_text: { color: (ARCO_WARNING), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_META) } }
                            }
                        }
                        check = <RowCheck> {}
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
                    padding: {left: 6, right: 6, top: 8, bottom: 2}
                    primary = <ArcoButton> { width: Fill }
                    secondary = <QuietButton> { width: Fill, height: 48 }
                }
            }
        }
    }
}

/// Segments one row has room for. An effort option with more levels lists them instead.
pub const SEGMENTS: usize = 6;
/// An option other than the effort takes segments with at most this many short choices.
const SELECT_SEGMENTS: usize = 4;
const SELECT_COLUMNS: usize = 10;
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
    /// A model of the model sheet: Kettu's mark, the name with its check, and its qualifier.
    Model {
        title: String,
        detail: String,
        chosen: bool,
        action: AppAction,
    },
    /// Kettu's action row with an icon tile: the attachment sources and the send modes.
    Action {
        icon: SheetIcon,
        title: String,
        detail: String,
        action: AppAction,
    },
    /// An agent for a new conversation, with a tag when a plan limit is nearly used up; the
    /// flag says it is used up.
    Agent {
        title: String,
        detail: String,
        tag: Option<(String, bool)>,
        chosen: bool,
        action: AppAction,
    },
    /// A hairline between groups of rows.
    Divider,
    /// Kettu's last line of a menu: a hairline, then one muted line about the choice.
    Footer(String),
}

/// The icon of an [`SheetRow::Action`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetIcon {
    File,
    Photo,
    Steer,
    Queue,
    Command,
}

#[derive(Debug, Clone)]
pub struct Segment {
    pub label: String,
    pub chosen: bool,
    pub action: AppAction,
}

/// Heights of one line of text in the rows, for the card's height: ROW, META (with its
/// spacing of 1.3) and TAG text. A line takes its point size times its spacing times 4/3, as
/// measured on the desktop build; each has a unit to spare.
const ROW_LINE: f64 = 19.0;
const META_LINE: f64 = 17.3;
const TAG_LINE: f64 = 14.2;
/// Columns of META text on one line of a phone's card.
const META_COLUMNS: usize = 40;

impl SheetRow {
    /// The height the row takes, for sizing the card.
    fn height(&self) -> f64 {
        let detailed = |detail: &str| {
            if detail.is_empty() {
                0.0
            } else {
                META_LINE + 1.0
            }
        };
        let lines = |text: &str| text_columns(text).div_ceil(META_COLUMNS).max(1) as f64;
        match self {
            Self::Header(_) => 14.0 + TAG_LINE,
            Self::Choice { detail, .. } | Self::Agent { detail, .. } => {
                20.0 + ROW_LINE + detailed(detail)
            }
            Self::Link { .. } => 20.0 + ROW_LINE,
            Self::Model { detail, .. } => (14.0 + ROW_LINE + detailed(detail)).max(46.0),
            Self::Segments { .. } => 14.0 + META_LINE + 6.0 + 36.0,
            Self::Note(text) => 14.0 + META_LINE * lines(text),
            Self::Footer(text) => 19.0 + META_LINE * lines(text),
            Self::Action { detail, .. } => 20.0 + (ROW_LINE + detailed(detail)).max(34.0),
            Self::Divider => 9.0,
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
        // Kettu's model menu opens without a heading: its first row names the models.
        Picker::Model { new_thread } => (String::new(), model_rows(state, *new_thread)),
        Picker::Request { request_id } => request_rows(state, request_id),
        Picker::Agents => agent_rows(state),
        Picker::SendMode => send_rows(state),
        Picker::Attach { new_thread } => attach_rows(state, *new_thread),
        Picker::Commands { new_thread } => command_rows(state, *new_thread),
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

/// The values of one option, like Kettu's permission menu: the ordinary choices first, then
/// after a hairline those that relax safeguards, in red.
fn value_rows(option: &ConfigOption, new_thread: bool) -> Vec<SheetRow> {
    let row = |choice: &arco_mobile_core::proto::ConfigChoice| {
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
    };
    let plain = option.choices.iter().filter(|choice| !choice.danger);
    let danger = option.choices.iter().filter(|choice| choice.danger);
    let mut rows: Vec<SheetRow> = plain.map(row).collect();
    let risky: Vec<SheetRow> = danger.map(row).collect();
    if !rows.is_empty() && !risky.is_empty() {
        rows.push(SheetRow::Divider);
    }
    rows.extend(risky);
    rows
}

/// Kettu's model menu: a "Model" heading over the first models, "More models", a hairline,
/// the reasoning effort and every short select as segments, the other options as rows that
/// open their values, and one line about the choice at the end.
fn model_rows(state: &AppState, new_thread: bool) -> Vec<SheetRow> {
    let options = state.options(new_thread);
    let Roles {
        model,
        effort,
        mode,
        other,
    } = options::roles(options);
    let mut rows = Vec::new();
    // What the chosen model says about itself beyond the line under its name.
    let mut about = None;
    if let Some(model) = model {
        rows.push(SheetRow::Header(tr!("模型", "Model").to_owned()));
        let (shown, more) = options::shown_models(model, SHOWN_MODELS);
        for choice in shown {
            let (name, qualifier) = options::split_model_name(&choice.name);
            let description = choice
                .description
                .as_deref()
                .map(crate::render::first_line)
                .filter(|line| !line.trim().is_empty());
            let chosen = choice.value == model.current_value;
            let detail = match (qualifier, description) {
                (Some(qualifier), description) => {
                    if chosen {
                        about = description.map(str::to_owned);
                    }
                    qualifier.to_owned()
                }
                (None, Some(description)) => description.to_owned(),
                (None, None) => String::new(),
            };
            rows.push(SheetRow::Model {
                title: crate::text::one_line(name, 30),
                detail,
                chosen,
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
    let mut controls = Vec::new();
    if let Some(effort) = effort {
        controls.push(effort_row(effort, new_thread));
    }
    let mut links = Vec::new();
    for option in other {
        match select_row(option, new_thread) {
            Some(row) => controls.push(row),
            None => links.push(link_row(option.name.clone(), option, new_thread)),
        }
    }
    if let Some(mode) = mode {
        links.insert(0, link_row(mode.name.clone(), mode, new_thread));
    }
    if !rows.is_empty() && !controls.is_empty() {
        rows.push(SheetRow::Divider);
    }
    rows.extend(controls);
    if !links.is_empty() {
        rows.push(SheetRow::Header(
            tr!("其他设置", "Other settings").to_owned(),
        ));
        rows.extend(links);
    }
    if rows.is_empty() {
        let loading = new_thread
            && state
                .session()
                .is_some_and(|session| session.new_thread.loading);
        rows.push(SheetRow::Note(
            if loading {
                tr!("正在加载选项…", "Loading options…")
            } else {
                tr!(
                    "这个智能体没有报告可以调整的设置，将使用它的默认值。",
                    "The agent reports no settings to change; its defaults apply."
                )
            }
            .to_owned(),
        ));
        return rows;
    }
    let running = !new_thread
        && state
            .session()
            .and_then(|session| session.thread.as_ref())
            .is_some_and(|thread| thread.is_active());
    let footer = if !state.is_ready() {
        tr!(
            "电脑离线，重新连接后才能更改。",
            "The computer is offline. Reconnect to change these."
        )
        .to_owned()
    } else if running {
        tr!(
            "回合进行中更改的设置，可能要到下一回合才生效。",
            "A change during a turn may apply from the next one."
        )
        .to_owned()
    } else if let Some(about) = about {
        about
    } else if effort.is_some() {
        tr!(
            "推理强度越高，思考越久，用量也越多。",
            "Higher effort thinks longer and uses more of your plan."
        )
        .to_owned()
    } else {
        return rows;
    };
    rows.push(SheetRow::Footer(footer));
    rows
}

/// The reasoning effort as segments with the agent's default first, or as a row that opens
/// the list when the levels do not fit one row or one of them relaxes safeguards.
fn effort_row(effort: &ConfigOption, new_thread: bool) -> SheetRow {
    let stops = options::effort_stops(effort);
    let title = tr!("推理强度", "Reasoning effort").to_owned();
    if stops.len() > SEGMENTS || effort.choices.iter().any(|choice| choice.danger) {
        return link_row(title, effort, new_thread);
    }
    let segments = stops
        .into_iter()
        .map(|stop| Segment {
            chosen: stop.value == effort.current_value,
            action: pick(new_thread, effort, stop.value),
            label: stop.label,
        })
        .collect();
    SheetRow::Segments { title, segments }
}

/// Kettu shows a short select, such as Codex's speed, as segments under its name. Longer
/// lists, long labels and choices that relax safeguards keep a row that opens the list.
fn select_row(option: &ConfigOption, new_thread: bool) -> Option<SheetRow> {
    let short = (2..=SELECT_SEGMENTS).contains(&option.choices.len())
        && option
            .choices
            .iter()
            .all(|choice| !choice.danger && text_columns(&choice.name) <= SELECT_COLUMNS);
    short.then(|| SheetRow::Segments {
        title: option.name.clone(),
        segments: option
            .choices
            .iter()
            .map(|choice| Segment {
                label: choice.name.trim().to_owned(),
                chosen: choice.value == option.current_value,
                action: pick(new_thread, option, &choice.value),
            })
            .collect(),
    })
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

/// Every installed agent, like Kettu's agent list: a tag says when its tightest plan limit is
/// at 90% or used up.
fn agent_rows(state: &AppState) -> (String, Vec<SheetRow>) {
    let Some(session) = state.session() else {
        return (String::new(), Vec::new());
    };
    let now = arco_mobile_core::now_ms();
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
            SheetRow::Agent {
                title: agent.name.clone(),
                detail,
                tag: prompt_input::limit_meter(&agent.rate_limits, now).and_then(limit_tag),
                chosen: session.new_thread.agent_id.as_deref() == Some(agent.id.as_str()),
                action: AppAction::ChooseAgent(agent.id.clone()),
            }
        })
        .collect();
    (tr!("选择智能体", "Agent").to_owned(), rows)
}

/// Kettu's tag for an agent's tightest limit: "5h 92%" from 90%, "5h used up" at 100%.
fn limit_tag(meter: prompt_input::LimitMeter) -> Option<(String, bool)> {
    match meter.percent {
        100.. => Some((trf!("{} 已用完", "{} used up", meter.window), true)),
        90.. => Some((format!("{} {}%", meter.window, meter.percent), false)),
        _ => None,
    }
}

/// Kettu's running-turn menu: into the turn now (for agents that take input mid-turn), or
/// after it.
fn send_rows(state: &AppState) -> (String, Vec<SheetRow>) {
    let can_steer = state.session().is_some_and(|session| session.can_steer());
    let mut rows = Vec::new();
    if can_steer {
        rows.push(SheetRow::Action {
            icon: SheetIcon::Steer,
            title: tr!("立即发送", "Send now").to_owned(),
            detail: tr!(
                "插入正在进行的回合，智能体会在工作中看到它。",
                "Goes into the running turn; the agent sees it while it works."
            )
            .to_owned(),
            action: AppAction::Send(SendMode::Steer),
        });
    }
    rows.push(SheetRow::Action {
        icon: SheetIcon::Queue,
        title: tr!("加入队列", "Queue it").to_owned(),
        detail: tr!(
            "当前回合结束后再发送，可以在队列里撤回。",
            "Sends after the running turn. You can take it back from the queue."
        )
        .to_owned(),
        action: AppAction::Send(SendMode::Queue),
    });
    (tr!("发送方式", "Send").to_owned(), rows)
}

/// Kettu's "Add to message" menu: a project file, and the phone's photos for agents that
/// accept images.
fn attach_rows(state: &AppState, new_thread: bool) -> (String, Vec<SheetRow>) {
    let mut rows = Vec::new();
    let project = new_thread
        || state
            .session()
            .and_then(|s| s.thread.as_ref()?.summary.as_ref()?.cwd.as_ref())
            .is_some();
    if project {
        rows.push(SheetRow::Action {
            icon: SheetIcon::File,
            title: tr!("项目文件", "Project file").to_owned(),
            detail: tr!(
                "从电脑上的项目里选一个文件，以 @路径 提及。",
                "Pick a file of the project on the computer; it is mentioned as @path."
            )
            .to_owned(),
            action: AppAction::AttachFile,
        });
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
        rows.push(SheetRow::Action {
            icon: SheetIcon::Photo,
            title: tr!("手机里的图片", "Photo from this phone").to_owned(),
            detail: trf!(
                "从相册选择，一条消息最多 {} 张。",
                "From your photos, up to {} per message.",
                arco_mobile_core::session::MAX_IMAGES
            ),
            action: AppAction::AttachImage,
        });
    }
    if !commands(state, new_thread).is_empty() {
        rows.push(SheetRow::Action {
            icon: SheetIcon::Command,
            title: tr!("斜杠命令", "Slash commands").to_owned(),
            detail: tr!(
                "把智能体的命令放到消息开头，由你发送。",
                "Puts one of the agent's commands in front of your message."
            )
            .to_owned(),
            action: AppAction::OpenPicker(Picker::Commands { new_thread }),
        });
    }
    (tr!("添加到消息", "Add to message").to_owned(), rows)
}

/// The slash commands the agent reports: the open conversation's, or for a new conversation
/// those that came with its options.
pub fn commands(state: &AppState, new_thread: bool) -> &[SlashCommand] {
    let Some(session) = state.session() else {
        return &[];
    };
    if new_thread {
        session
            .new_thread
            .options
            .as_ref()
            .map_or(&[], |options| &options.commands)
    } else {
        session
            .thread
            .as_ref()
            .map_or(&[], |thread| &thread.commands)
    }
}

/// Kettu's command list: each command with what it does or what it takes.
fn command_rows(state: &AppState, new_thread: bool) -> (String, Vec<SheetRow>) {
    let rows = commands(state, new_thread)
        .iter()
        .map(|command| SheetRow::Choice {
            title: format!("/{}", command.name),
            detail: command
                .description
                .as_deref()
                .or(command.input_hint.as_deref())
                .map(crate::render::first_line)
                .unwrap_or_default()
                .to_owned(),
            chosen: false,
            danger: false,
            action: AppAction::InsertCommand(command.name.clone()),
        })
        .collect();
    (tr!("斜杠命令", "Slash commands").to_owned(), rows)
}

/// `text` with the slash command `name` in front, as Kettu's command menu leaves the draft: one
/// of the agent's `commands`, or the start of one, already at its start gives way, and the rest
/// follows after one space. Other text starting with "/", such as a path, stays.
pub fn with_command(text: &str, name: &str, commands: &[SlashCommand]) -> String {
    let rest = text.trim_start();
    let rest = match rest.strip_prefix('/') {
        Some(typed) => {
            let (word, after) = typed.split_once(char::is_whitespace).unwrap_or((typed, ""));
            if commands
                .iter()
                .any(|command| command.name.starts_with(word))
            {
                after.trim_start()
            } else {
                rest
            }
        }
        None => rest,
    };
    if rest.is_empty() {
        format!("/{name} ")
    } else {
        format!("/{name} {rest}")
    }
}

/// Shows the sheet's heading, or none when it has none.
pub fn fill_title(cx: &mut Cx, sheet: &ViewRef, title: &str) {
    sheet
        .view(ids!(title_box))
        .set_visible(cx, !title.is_empty());
    style::set_label(cx, &sheet.label(ids!(title)), title);
}

/// What each row does, built with the rows, so a tap acts on the row the user saw even if the
/// lists change before it lands.
pub fn hits(rows: &[SheetRow]) -> Vec<SheetHit> {
    rows.iter()
        .map(|row| match row {
            SheetRow::Choice { action, .. }
            | SheetRow::Link { action, .. }
            | SheetRow::Model { action, .. }
            | SheetRow::Action { action, .. }
            | SheetRow::Agent { action, .. } => SheetHit::Tap(action.clone()),
            SheetRow::Segments { segments, .. } => SheetHit::Segments(
                segments
                    .iter()
                    .map(|segment| segment.action.clone())
                    .collect(),
            ),
            SheetRow::Header(_) | SheetRow::Note(_) | SheetRow::Footer(_) | SheetRow::Divider => {
                SheetHit::None
            }
        })
        .collect()
}

/// Draws `rows` into the sheet's list. A row drawn before keeps what it shows unless the rows
/// `changed` since, so scrolling and redraws set nothing.
pub fn draw_rows(cx: &mut Cx2d, widget: &WidgetRef, rows: &[SheetRow], changed: bool) {
    let list = widget.as_portal_list();
    let Some(mut list) = list.borrow_mut() else {
        return;
    };
    list.set_item_range(cx, 0, rows.len());
    while let Some(index) = list.next_visible_item(cx) {
        let Some(row) = rows.get(index) else {
            continue;
        };
        let (item, existed) = list.item_with_existed(cx, index, template(row));
        if !existed || changed {
            fill_row(cx, &item, row);
        }
        item.draw_all(cx, &mut Scope::empty());
    }
}

/// The list template that draws `row`.
fn template(row: &SheetRow) -> LiveId {
    match row {
        SheetRow::Header(_) => live_id!(Header),
        SheetRow::Choice { .. } => live_id!(Choice),
        SheetRow::Link { .. } => live_id!(Link),
        SheetRow::Segments { .. } => live_id!(Segments),
        SheetRow::Note(_) => live_id!(Note),
        SheetRow::Model { .. } => live_id!(Model),
        SheetRow::Action { icon, .. } => match icon {
            SheetIcon::File => live_id!(ActionFile),
            SheetIcon::Photo => live_id!(ActionPhoto),
            SheetIcon::Steer => live_id!(ActionSteer),
            SheetIcon::Queue => live_id!(ActionQueue),
            SheetIcon::Command => live_id!(ActionCommand),
        },
        SheetRow::Agent { .. } => live_id!(Agent),
        SheetRow::Divider => live_id!(Divider),
        SheetRow::Footer(_) => live_id!(Footer),
    }
}

fn fill_row(cx: &mut Cx, item: &WidgetRef, row: &SheetRow) {
    match row {
        SheetRow::Header(text) | SheetRow::Note(text) | SheetRow::Footer(text) => {
            item.label(ids!(text)).set_text(cx, text);
        }
        SheetRow::Choice {
            title,
            detail,
            chosen,
            danger,
            ..
        } => {
            fill_text(cx, item, title, detail, *danger);
            item.view(ids!(check)).set_visible(cx, *chosen);
        }
        SheetRow::Model {
            title,
            detail,
            chosen,
            ..
        } => {
            fill_text(cx, item, title, detail, false);
            item.view(ids!(check)).set_visible(cx, *chosen);
        }
        SheetRow::Action { title, detail, .. } => fill_text(cx, item, title, detail, false),
        SheetRow::Agent {
            title,
            detail,
            tag,
            chosen,
            ..
        } => {
            fill_text(cx, item, title, detail, false);
            item.view(ids!(check)).set_visible(cx, *chosen);
            item.view(ids!(tag_box)).set_visible(cx, tag.is_some());
            if let Some((text, used_up)) = tag {
                let label = item.label(ids!(tag));
                label.set_text(cx, text);
                let ink = rgb(if *used_up {
                    style::ARCO_DANGER
                } else {
                    style::ARCO_WARNING
                });
                label.apply_over(cx, live! { draw_text: { color: (ink) } });
            }
        }
        SheetRow::Link {
            title,
            value,
            danger,
            ..
        } => {
            item.label(ids!(name)).set_text(cx, title);
            let label = item.label(ids!(value));
            label.set_text(cx, value);
            let ink = rgb(if *danger {
                style::ARCO_DANGER
            } else {
                style::ARCO_MUTED
            });
            label.apply_over(cx, live! { draw_text: { color: (ink) } });
        }
        SheetRow::Segments { title, segments } => {
            item.label(ids!(name)).set_text(cx, title);
            // Five or six stops take Kettu's smaller labels, so each still fits.
            let size = if segments.len() > 4 { 9.0 } else { 10.1 };
            for (position, id) in SEGMENT_IDS.iter().enumerate() {
                let button = item.button(id);
                let Some(segment) = segments.get(position) else {
                    button.set_visible(cx, false);
                    continue;
                };
                button.set_visible(cx, true);
                button.set_text(cx, &segment.label);
                let chosen = if segment.chosen { 1.0 } else { 0.0 };
                let ink = rgb(if segment.chosen {
                    style::ARCO_TEXT
                } else {
                    style::ARCO_TEXT2
                });
                button.apply_over(
                    cx,
                    live! {
                        draw_bg: { chosen: (chosen) }
                        draw_text: { color: (ink), color_hover: (ink), color_down: (ink), color_focus: (ink), text_style: { font_size: (size) } }
                    },
                );
            }
        }
        SheetRow::Divider => {}
    }
}

/// A row's title and the line under it; a choice that relaxes safeguards reads red.
fn fill_text(cx: &mut Cx, item: &WidgetRef, title: &str, detail: &str, danger: bool) {
    let name = item.label(ids!(name));
    name.set_text(cx, title);
    item.view(ids!(detail_box))
        .set_visible(cx, !detail.is_empty());
    let description = item.label(ids!(description));
    description.set_text(cx, detail);
    let (ink, muted) = if danger {
        (
            rgb(style::ARCO_DANGER),
            style::rgba(style::ARCO_DANGER, 0.85),
        )
    } else {
        (rgb(style::ARCO_TEXT), rgb(style::ARCO_MUTED))
    };
    name.apply_over(cx, live! { draw_text: { color: (ink) } });
    description.apply_over(cx, live! { draw_text: { color: (muted) } });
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

/// What the sheet takes around its list: the card's padding and shadow band, the holder's
/// margin, a heading, and Kettu's clearance above the card.
const SHEET_CHROME: f64 = 88.0;

/// Sizes the sheet's list to its rows, up to [`LIST_MAX`] and to what a screen of
/// `screen_height` leaves it (0 before the screen was drawn), so the card never runs past the
/// top of a short screen: the list scrolls instead.
pub fn fit_list(cx: &mut Cx, sheet: &ViewRef, rows: &[SheetRow], screen_height: f64) {
    let room = if screen_height > 0.0 {
        (screen_height - SHEET_CHROME).clamp(120.0, LIST_MAX)
    } else {
        LIST_MAX
    };
    let height: f64 = rows
        .iter()
        .map(SheetRow::height)
        .sum::<f64>()
        .clamp(42.0, room);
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

/// How many columns `text` takes, a wide character counting two.
fn text_columns(text: &str) -> usize {
    text.trim()
        .chars()
        .map(|ch| if ch.is_ascii() { 1 } else { 2 })
        .sum()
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
        let (title, rows) = picker_rows(&state);
        // Like Kettu's model menu: no heading, the models under their own header.
        assert!(title.is_empty());
        assert!(matches!(&rows[0], SheetRow::Header(text) if text == "模型"));
        let models: Vec<_> = rows
            .iter()
            .filter_map(|row| match row {
                SheetRow::Model { title, chosen, .. } => Some((title.as_str(), *chosen)),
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
        let segments: Vec<_> = rows
            .iter()
            .filter_map(|row| match row {
                SheetRow::Segments { title, segments } => Some((title.as_str(), segments)),
                _ => None,
            })
            .collect();
        let labels = |segments: &Vec<Segment>| -> Vec<(String, bool)> {
            segments
                .iter()
                .map(|segment| (segment.label.clone(), segment.chosen))
                .collect()
        };
        // The effort, then the short speed select, both as segments.
        assert_eq!(segments.len(), 2);
        assert_eq!(
            labels(segments[0].1),
            [
                ("Low".to_owned(), false),
                ("Medium".to_owned(), false),
                ("High".to_owned(), true)
            ]
        );
        assert!(
            matches!(&segments[0].1[0].action, AppAction::PickOption { option_id, value, .. }
            if option_id == "effort" && value == "low")
        );
        assert_eq!(segments[1].0, "speed");
        assert!(
            matches!(&segments[1].1[1].action, AppAction::PickOption { option_id, value, .. }
            if option_id == "speed" && value == "fast")
        );
        // The access mode, which can relax safeguards, keeps its row that opens the list.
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
        assert_eq!(links[1..], [("sandbox", "full", true)]);
        // One line about the choice ends the menu; offline, it says how to change things.
        assert!(matches!(rows.last(), Some(SheetRow::Footer(text)) if text.contains("离线")));
        // Every row that does something is reachable as it was drawn.
        let hits = hits(&rows);
        assert_eq!(hits.len(), rows.len());
        assert!(
            hits.iter()
                .any(|hit| matches!(hit, SheetHit::Segments(actions) if actions.len() == 2))
        );
    }

    #[test]
    fn an_agent_without_options_says_so() {
        let state = state_with(Vec::new());
        let (_, rows) = picker_rows(&state);
        assert!(matches!(&rows[..], [SheetRow::Note(text)] if text.contains("默认值")));
    }

    #[test]
    fn choices_that_relax_safeguards_come_last_after_a_hairline() {
        let mut sandbox = option(
            "sandbox",
            ConfigCategory::Mode,
            "read",
            &["full", "read", "write"],
        );
        sandbox.choices[0].description = Some("No sandbox".into());
        let rows = value_rows(&sandbox, false);
        let titles: Vec<_> = rows
            .iter()
            .map(|row| match row {
                SheetRow::Choice { title, danger, .. } => format!("{title}:{danger}"),
                SheetRow::Divider => "-".to_owned(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(titles, ["read:false", "write:false", "-", "full:true"]);
        assert!(
            matches!(&rows[3], SheetRow::Choice { detail, .. } if detail.ends_with("No sandbox"))
        );
        // Without such a choice there is no hairline.
        let speed = option("speed", ConfigCategory::Other, "a", &["a", "b"]);
        assert!(
            !value_rows(&speed, false)
                .iter()
                .any(|row| matches!(row, SheetRow::Divider))
        );
    }

    #[test]
    fn long_or_risky_selects_keep_their_row() {
        let long = option(
            "tier",
            ConfigCategory::Other,
            "a",
            &["a", "b", "c", "d", "e"],
        );
        assert!(select_row(&long, false).is_none());
        let wordy = option(
            "x",
            ConfigCategory::Other,
            "a",
            &["a", "a much longer label"],
        );
        assert!(select_row(&wordy, false).is_none());
        let risky = option("y", ConfigCategory::Other, "a", &["a", "full"]);
        assert!(select_row(&risky, false).is_none());
        let single = option("z", ConfigCategory::Other, "a", &["a"]);
        assert!(select_row(&single, false).is_none());
    }

    #[test]
    fn a_slash_command_goes_in_front_of_the_draft() {
        let commands = ["review", "help"].map(|name| SlashCommand {
            name: name.into(),
            description: None,
            input_hint: None,
        });
        assert_eq!(with_command("", "help", &commands), "/help ");
        assert_eq!(
            with_command("  fix the test", "review", &commands),
            "/review fix the test"
        );
        // A command, or the start of one, already typed at the start gives way; the rest stays.
        assert_eq!(
            with_command("/rev fix it", "review", &commands),
            "/review fix it"
        );
        assert_eq!(with_command("/help", "review", &commands), "/review ");
        assert_eq!(with_command("/", "help", &commands), "/help ");
        // A path is the user's own text.
        assert_eq!(
            with_command("/src/app.rs fails", "help", &commands),
            "/help /src/app.rs fails"
        );
    }

    #[test]
    fn the_add_menu_offers_the_agents_commands() {
        let mut state = state_with(Vec::new());
        let session = &mut state.active.as_mut().unwrap().session;
        session.new_thread.options.as_mut().unwrap().commands = vec![SlashCommand {
            name: "compact".into(),
            description: Some("Summarize the conversation".into()),
            input_hint: None,
        }];
        state.picker = Some(Picker::Attach { new_thread: true });
        let (_, rows) = picker_rows(&state);
        assert!(rows.iter().any(|row| matches!(
            row,
            SheetRow::Action {
                icon: SheetIcon::Command,
                action: AppAction::OpenPicker(Picker::Commands { new_thread: true }),
                ..
            }
        )));
        state.picker = Some(Picker::Commands { new_thread: true });
        let (_, rows) = picker_rows(&state);
        assert!(
            matches!(&rows[..], [SheetRow::Choice { title, detail, action: AppAction::InsertCommand(name), .. }]
            if title == "/compact" && detail == "Summarize the conversation" && name == "compact")
        );
    }

    #[test]
    fn agents_say_when_a_plan_limit_is_nearly_used_up() {
        let meter = |percent| prompt_input::LimitMeter {
            window: "5h".into(),
            percent,
        };
        assert_eq!(limit_tag(meter(89)), None);
        assert_eq!(limit_tag(meter(92)), Some(("5h 92%".to_owned(), false)));
        assert_eq!(limit_tag(meter(100)), Some(("5h 已用完".to_owned(), true)));
    }
}
