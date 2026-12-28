//! Workflows: work that several agents hand to each other, with steps where the user decides.
//! The list shows every run with how far it is; a run's page shows its steps on a line, what each
//! one answered, and what the user can do about a step that waits; the form starts a run from a
//! workflow saved on the computer. Workflows are drawn on the desktop, the phone follows and
//! steers them.

use std::collections::HashMap;

use arco_mobile_core::{
    proto::rpc::{
        WorkflowRemedy, WorkflowRun, WorkflowRunStatus, WorkflowStepStatus, WorkflowTemplate,
    },
    session::{Session, StepAction},
    tr, trf,
    workflows::{Step, progress, steps},
};
use makepad_widgets::*;

use crate::{
    app::project_name,
    screens::threads::fill_section,
    state::{AppAction, AppState, Tab},
    style::{self, set_button, set_enabled, set_label},
    text,
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::screens::threads::*;
    use crate::screens::projects::*;

    // One run: its name and time, the step it is at, and how much of it is done.
    RunRow = <TapGroupRow> {
        padding: {left: 14, right: 14, top: 12, bottom: 14}
        align: {y: 0.0}
        draw_bg: { inset: 64.0 }
        tile = <SymbolTile> {
            width: 38, height: 38
            margin: {top: 1}
            draw_bg: { corner: 11.0 }
            icon = {
                icon_walk: { width: 24, height: 24 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/tab-workflows-on.svg") }
            }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 2
            <View> {
                width: Fill, height: Fit
                spacing: 8
                align: {y: 0.5}
                title = <LineText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_BODY) } } }
                when = <Label> {
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } }
                }
            }
            <View> {
                width: Fill, height: Fit
                spacing: 8
                align: {y: 0.5}
                now = <LineText> { draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SUB) } } }
                state = <Label> {
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <ArcoStrong> { font_size: (ARCO_SIZE_META) } }
                }
            }
            bar = <ShareBar> { height: 4, margin: {top: 8} }
        }
    }

    pub WorkflowsScreen = {{WorkflowsScreen}} {
        width: Fill, height: Fill
        flow: Down
        show_bg: true, draw_bg: { color: (ARCO_DESK) }
        list = <PortalList> {
            width: Fill, height: Fill
            reuse_items: true
            scroll_bar: { bar_size: 0.0 }
            Head = <PageTitleRow> { heading = <LargeTitle> {} }
            Status = <StatusRow> {}
            Section = <GroupHeading> {}
            Run = <RunRow> {}
            Note = <PageNote> {
                icon_box = { note_icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/tab-workflows.svg") } } }
            }
            More = <View> {
                width: Fill, height: Fit
                padding: 18
                align: {x: 0.5}
                more = <QuietButton> { enable_long_press: true }
            }
            Tail = <View> { width: Fill, height: 116 }
        }
    }

    // What a run is about: its task and how far it is.
    SummaryCard = <GroupCard> {
        margin: {left: 16, right: 16, top: 8}
        padding: 18
        spacing: 12
        <View> {
            width: Fill, height: Fit
            spacing: 10
            align: {y: 0.5}
            state_dot = <StateDot> {}
            state = <Label> {
                width: Fill
                padding: 0
                draw_text: { color: (ARCO_TEXT), text_style: <ArcoStrong> { font_size: (ARCO_SIZE_BODY) } }
            }
            count = <Label> {
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SUB) } }
            }
        }
        bar = <ShareBar> {}
        task_box = <View> {
            width: Fill, height: Fit
            task = <ArcoText> { width: Fill, draw_text: { text_style: { font_size: (ARCO_SIZE_PILL) } } }
        }
        facts = <MutedText> { width: Fill }
    }

    // A step that waits for the user: what it asks, why it stopped, and what can be done.
    AttentionCard = <GroupCard> {
        margin: {left: 16, right: 16, top: 14}
        padding: 18
        spacing: 10
        <View> {
            width: Fill, height: Fit
            spacing: 8
            align: {y: 0.5}
            <Symbol> { draw_icon: { svg_file: dep("crate://self/resources/icons/hand.svg"), color: (ARCO_ORANGE) } }
            title = <LineText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_HEAD) } } }
        }
        question = <ArcoText> { width: Fill }
        reason_box = <View> {
            width: Fill, height: Fit
            reason = <MutedText> { width: Fill }
        }
        <View> {
            width: Fill, height: Fit
            margin: {top: 6}
            spacing: 10
            second = <QuietButton> { width: Fill, height: 48, enable_long_press: true }
            main = <ArcoButton> { width: Fill, height: 48, enable_long_press: true }
        }
    }

    // A step on the line that joins the run's steps.
    StepRow = <TapGroupRow> {
        padding: {left: 16, right: 12, top: 13, bottom: 13}
        spacing: 14
        align: {y: 0.0}
        draw_bg: {
            inset: 58.0
            instance above: 1.0
            instance below: 1.0
            fn pixel(self) -> vec4 {
                let size = self.rect_size;
                let p = self.pos * size;
                let px = self.px_size(p);
                let up = self.corner * 3.0 * (1.0 - self.first);
                let down = self.corner * 3.0 * (1.0 - self.last);
                let edge = self.shape(p + vec2(0.0, up), size + vec2(0.0, up + down), self.corner);
                let fill = mix(self.color, self.pressed, self.down);
                let part = step(size.y - px, p.y) * step(self.inset, p.x) * (1.0 - self.last) * self.line.w;
                // The line runs through the middle of the 28-unit symbol, 14 from the top.
                let rail = clamp(1.4 - abs(p.x - 30.0), 0.0, 1.0);
                let on_rail = rail * max(step(p.y, 12.0) * self.above, step(42.0, p.y) * self.below) * self.line.w;
                let ink = mix(fill.xyz, self.line.xyz, max(part, on_rail));
                let a = clamp(0.5 - edge / px, 0.0, 1.0) * fill.w;
                return vec4(ink * a, a);
            }
        }
        mark = <Symbol> { icon_walk: { width: 28, height: 28 } }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 3
            padding: {top: 3}
            <View> {
                width: Fill, height: Fit
                spacing: 8
                align: {y: 0.5}
                title = <LineText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_BODY) } } }
                state = <Label> {
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } }
                }
            }
            facts = <LineText> { draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } } }
            result_box = <View> {
                width: Fill, height: Fit
                padding: {top: 3}
                result = <ArcoText> { width: Fill, draw_text: { color: (ARCO_TEXT2), text_style: { font_size: (ARCO_SIZE_SUB) } } }
            }
        }
        chevron = <View> {
            width: 14, height: Fit
            padding: {top: 6}
            <ChevronMark> {}
        }
    }

    // An action on the whole run, as the last card of its page.
    ActionRow = <TapGroupRow> {
        margin: {top: 18}
        padding: {top: 14, bottom: 14}
        align: {x: 0.5, y: 0.5}
        text = <Label> {
            padding: 0
            draw_text: { color: (ARCO_DANGER), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_BODY) } }
        }
    }

    pub WorkflowScreen = {{WorkflowScreen}} {
        width: Fill, height: Fill
        flow: Down
        show_bg: true, draw_bg: { color: (ARCO_DESK) }
        icon_done: dep("crate://self/resources/icons/done.svg"),
        icon_running: dep("crate://self/resources/icons/running.svg"),
        icon_waiting: dep("crate://self/resources/icons/waiting.svg"),
        icon_failed: dep("crate://self/resources/icons/failed.svg"),
        icon_pending: dep("crate://self/resources/icons/pending.svg"),
        list = <PortalList> {
            width: Fill, height: Fill
            scroll_bar: { bar_size: 0.0 }
            Summary = <SummaryCard> {}
            Attention = <AttentionCard> {}
            Section = <GroupHeading> {}
            Step = <StepRow> {}
            Action = <ActionRow> {}
            Note = <PageNote> {}
            Tail = <View> { width: Fill, height: 40 }
        }
    }

    // A workflow to start: its name, its steps in a line, and a check once chosen.
    TemplateRow = <TapGroupRow> {
        padding: {left: 16, right: 14, top: 12, bottom: 12}
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 2
            title = <LineText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_BODY) } } }
            facts = <LineText> { draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } } }
        }
        check = <View> {
            width: Fit, height: Fit
            <CheckMark> {}
        }
    }

    FormRow = <TapGroupRow> {
        padding: {left: 16, right: 12, top: 13, bottom: 13}
        name = <Label> {
            padding: 0
            draw_text: { color: (ARCO_TEXT), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_BODY) } }
        }
        value = <LineText> {
            align: {x: 1.0}
            draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_BODY) } }
        }
        <ChevronMark> {}
    }

    TaskRow = <GroupRow> {
        padding: 4
        task = <Field> {
            is_multiline: true
            height: Fit { min: 108, max: 240 }
            draw_bg: { fill_color: #00000000 }
            draw_text: { text_style: <ConversationBody> { line_spacing: 1.36 } }
        }
    }

    pub NewWorkflowScreen = {{NewWorkflowScreen}} {
        width: Fill, height: Fill
        flow: Down
        show_bg: true, draw_bg: { color: (ARCO_DESK) }
        list = <PortalList> {
            width: Fill, height: Fill
            scroll_bar: { bar_size: 0.0 }
            Section = <GroupHeading> {}
            Template = <TemplateRow> {}
            Project = <FormRow> {}
            Task = <TaskRow> {}
            Note = <View> {
                width: Fill, height: Fit
                padding: {left: 32, right: 32, top: 8, bottom: 4}
                text = <MutedText> { width: Fill }
            }
            Tail = <View> { width: Fill, height: 24 }
        }
        <View> {
            width: Fill, height: Fit
            padding: {left: 16, right: 16, top: 8, bottom: 14}
            start = <ArcoButton> {
                width: Fill
                draw_icon: { svg_file: dep("crate://self/resources/icons/play.svg") }
            }
        }
    }
}

// --- the list ---------------------------------------------------------------------------------

/// One line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    Head,
    Status,
    Section(&'static str, usize),
    Run(usize),
    More,
    Note(String, String),
    Tail,
}

fn lines(session: &Session, tab: bool) -> Vec<Line> {
    let view = &session.workflows;
    let mut lines = Vec::new();
    if tab {
        lines.push(Line::Head);
    }
    if session.link() != &arco_mobile_core::session::Link::Ready {
        lines.push(Line::Status);
    }
    let start = lines.len();
    for (statuses, title) in [
        (
            &[WorkflowRunStatus::NeedsAttention][..],
            tr!("等你处理", "Needs you"),
        ),
        (&[WorkflowRunStatus::Running], tr!("进行中", "In progress")),
        (
            &[WorkflowRunStatus::Done, WorkflowRunStatus::Stopped],
            tr!("已结束", "Finished"),
        ),
    ] {
        let runs: Vec<Line> = (0..view.runs.len())
            .filter(|&index| statuses.contains(&view.runs[index].status))
            .map(Line::Run)
            .collect();
        if !runs.is_empty() {
            lines.push(Line::Section(title, runs.len()));
            lines.extend(runs);
        }
    }
    if view.has_more() {
        lines.push(Line::More);
    }
    if lines.len() == start {
        lines.push(if let Some(error) = &view.error {
            Line::Note(tr!("读不到工作流", "Could not load workflows").to_owned(), error.clone())
        } else if view.loading || !view.loaded {
            Line::Note(tr!("正在读取…", "Loading…").to_owned(), String::new())
        } else {
            Line::Note(
                tr!("还没有工作流", "No workflows yet").to_owned(),
                // Only the tab has the button that starts one.
                if tab {
                    tr!(
                        "工作流让几个智能体接力完成一件事。在电脑上画好流程，就可以点右下角按钮启动。",
                        "A workflow lets several agents hand a task to each other. Draw one on the computer, then start it with the button below."
                    )
                } else {
                    tr!(
                        "工作流让几个智能体接力完成一件事。在电脑上画好流程，就可以从这里启动和跟进。",
                        "A workflow lets several agents hand a task to each other. Draw one on the computer, then start and follow it here."
                    )
                }
                .to_owned(),
            )
        });
    }
    lines.push(Line::Tail);
    lines
}

/// How a run stands: its name, its color, and the ink for text of that color.
fn run_state(status: WorkflowRunStatus) -> (&'static str, u32, u32) {
    match status {
        WorkflowRunStatus::Running => (tr!("进行中", "Running"), style::BLUE, style::BLUE),
        WorkflowRunStatus::NeedsAttention => (
            tr!("等你处理", "Needs you"),
            style::ORANGE,
            style::ORANGE_INK,
        ),
        WorkflowRunStatus::Done => (tr!("已完成", "Done"), style::GREEN, style::GREEN_INK),
        WorkflowRunStatus::Stopped => (tr!("已停止", "Stopped"), style::GRAY, style::MUTED),
    }
}

fn step_state(status: WorkflowStepStatus) -> (&'static str, u32) {
    match status {
        WorkflowStepStatus::Pending => (tr!("未开始", "Not started"), style::MUTED),
        WorkflowStepStatus::Queued => (tr!("即将开始", "Starting"), style::BLUE),
        WorkflowStepStatus::Running => (tr!("进行中", "Running"), style::BLUE),
        WorkflowStepStatus::AwaitingInput => (tr!("等你回答", "Asks you"), style::ORANGE_INK),
        WorkflowStepStatus::AwaitingDecision => {
            (tr!("等你决定", "Your decision"), style::ORANGE_INK)
        }
        WorkflowStepStatus::Rejected => (tr!("已退回", "Sent back"), style::ORANGE_INK),
        WorkflowStepStatus::AwaitingFix => (tr!("等待修改", "Awaiting changes"), style::MUTED),
        WorkflowStepStatus::NeedsAttention => (tr!("已暂停", "Paused"), style::RED_INK),
        WorkflowStepStatus::Done => (tr!("已完成", "Done"), style::GREEN_INK),
        WorkflowStepStatus::Stopped => (tr!("已停止", "Stopped"), style::MUTED),
    }
}

/// The step a run is at: one that waits for the user, else one that works, else the last done.
fn current_step(run: &WorkflowRun) -> Option<Step<'_>> {
    let find =
        |wanted: &[WorkflowStepStatus]| steps(run).find(|step| wanted.contains(&step.status()));
    find(&[
        WorkflowStepStatus::AwaitingDecision,
        WorkflowStepStatus::AwaitingInput,
        WorkflowStepStatus::NeedsAttention,
    ])
    .or_else(|| find(&[WorkflowStepStatus::Running, WorkflowStepStatus::Queued]))
    .or_else(|| {
        steps(run)
            .filter(|step| step.status() == WorkflowStepStatus::Done)
            .last()
    })
}

#[derive(Live, LiveHook, Widget)]
pub struct WorkflowsScreen {
    #[deref]
    view: View,
    /// The run each drawn row stands for.
    #[rust]
    drawn: HashMap<usize, String>,
}

impl Widget for WorkflowsScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let list = self.portal_list(ids!(list));
        let mut intents = Vec::new();
        for (row, _) in super::tapped_rows(&list, actions) {
            if let Some(run) = self.drawn.get(&row) {
                intents.push(WorkAction::OpenWorkflow(run.clone()));
            }
        }
        for (_, item) in list.items_with_actions(actions) {
            if item.button(ids!(more)).clicked(actions) {
                intents.push(WorkAction::MoreWorkflows);
            }
            if item.button(ids!(retry)).clicked(actions) {
                intents.push(WorkAction::RefreshWorkflows);
            }
        }
        for intent in intents {
            cx.widget_action(self.widget_uid(), &scope.path, AppAction::Work(intent));
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let Some(state) = scope.data.get::<AppState>() else {
                continue;
            };
            let Some(session) = state.session() else {
                continue;
            };
            let lines = lines(session, state.tab() == Some(Tab::Workflows));
            let list = widget.as_portal_list();
            super::keep_in_range(&list, lines.len());
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            self.drawn.clear();
            list.set_item_range(cx, 0, lines.len());
            while let Some(index) = list.next_visible_item(cx) {
                let Some(line) = lines.get(index) else {
                    continue;
                };
                let row = match line {
                    Line::Head => {
                        let row = list.item(cx, index, live_id!(Head));
                        set_label(cx, &row.label(ids!(heading)), tr!("工作流", "Workflows"));
                        row
                    }
                    Line::Status => {
                        let row = list.item(cx, index, live_id!(Status));
                        super::projects::fill_status(cx, &row, state, session);
                        row
                    }
                    Line::Section(title, count) => {
                        let row = list.item(cx, index, live_id!(Section));
                        fill_section(cx, &row, title, Some(*count));
                        row
                    }
                    Line::Run(position) => {
                        let row = list.item(cx, index, live_id!(Run));
                        let run = &session.workflows.runs[*position];
                        let (first, last) =
                            super::run_ends(&lines, index, |line| matches!(line, Line::Run(_)));
                        style::place_in_group(cx, &row, first, last);
                        fill_run(cx, &row, run);
                        self.drawn.insert(index, run.id.clone());
                        row
                    }
                    Line::More => {
                        let row = list.item(cx, index, live_id!(More));
                        let more = row.button(ids!(more));
                        set_button(
                            cx,
                            &more,
                            if session.workflows.loading {
                                tr!("正在加载…", "Loading…")
                            } else {
                                tr!("加载更多", "Load more")
                            },
                        );
                        set_enabled(cx, &more, !session.workflows.loading);
                        row
                    }
                    Line::Note(title, text) => {
                        let row = list.item(cx, index, live_id!(Note));
                        set_label(cx, &row.label(ids!(title)), title);
                        set_label(cx, &row.label(ids!(text)), text);
                        let retry = row.button(ids!(retry));
                        retry.set_visible(cx, session.workflows.error.is_some());
                        set_button(cx, &retry, tr!("重试", "Try again"));
                        row
                    }
                    Line::Tail => list.item(cx, index, live_id!(Tail)),
                };
                row.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}

fn fill_run(cx: &mut Cx2d, row: &WidgetRef, run: &WorkflowRun) {
    let (state, color, ink) = run_state(run.status);
    let (color, ink) = (style::rgb(color), style::rgb(ink));
    row.view(ids!(tile))
        .apply_over(cx, live! { draw_bg: { color: (color) } });
    let task = run
        .task
        .as_deref()
        .map(text::flat)
        .filter(|task| !task.is_empty());
    let name = text::flat(&run.template.name);
    set_label(
        cx,
        &row.label(ids!(title)),
        task.as_deref().unwrap_or(&name),
    );
    set_label(
        cx,
        &row.label(ids!(when)),
        &super::short_ago(run.updated_at),
    );
    let at = current_step(run).map_or_else(String::new, |step| text::flat(&step.step.title));
    let now = [name.as_str(), project_name(&run.cwd), at.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty() && (task.is_some() || *part != name))
        .collect::<Vec<_>>()
        .join(" · ");
    set_label(cx, &row.label(ids!(now)), &now);
    let label = row.label(ids!(state));
    set_label(cx, &label, state);
    label.apply_over(cx, live! { draw_text: { color: (ink) } });
    fill_bar(cx, row, run);
}

fn fill_bar(cx: &mut Cx2d, row: &WidgetRef, run: &WorkflowRun) {
    let (done, all) = progress(run);
    let share = done as f64 / all.max(1) as f64;
    let color = style::rgb(run_state(run.status).1);
    row.view(ids!(bar))
        .apply_over(cx, live! { draw_bg: { share: (share), color: (color) } });
}

// --- one run ----------------------------------------------------------------------------------

/// One line of a run's page. Steps are named by their place in the template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Summary,
    Attention(usize),
    Section,
    Step(usize),
    Stop,
    Archive,
    Gone,
    Tail,
}

fn parts(run: Option<&WorkflowRun>) -> Vec<Part> {
    let Some(run) = run else {
        return vec![Part::Gone];
    };
    let mut parts = vec![Part::Summary];
    let live = matches!(
        run.status,
        WorkflowRunStatus::Running | WorkflowRunStatus::NeedsAttention
    );
    parts.extend(
        steps(run)
            .enumerate()
            // A step that waits for a decision has no attention entry of its own; a paused one has.
            .filter(|(_, step)| {
                live && (step.attention.is_some()
                    || step.status() == WorkflowStepStatus::AwaitingDecision)
            })
            .map(|(index, _)| Part::Attention(index)),
    );
    parts.push(Part::Section);
    parts.extend((0..run.template.steps.len()).map(Part::Step));
    parts.push(match run.status {
        WorkflowRunStatus::Running | WorkflowRunStatus::NeedsAttention => Part::Stop,
        WorkflowRunStatus::Done | WorkflowRunStatus::Stopped => Part::Archive,
    });
    parts.push(Part::Tail);
    parts
}

/// What the two buttons of a waiting step do: the main one, and the other when there is one.
fn answers(step: &Step) -> ((&'static str, StepAction), Option<(&'static str, Answer)>) {
    let stop = (
        tr!("停止这一步", "Stop this step"),
        Answer::Act(StepAction::Stop),
    );
    match step.attention.map(|attention| attention.remedy) {
        Some(WorkflowRemedy::Decide) | None => (
            (tr!("通过", "Approve"), StepAction::Approve),
            // Without a step to go back to there is nothing to send.
            (!step.step.send_back.is_empty())
                .then_some((tr!("退回修改…", "Send back…"), Answer::SendBack)),
        ),
        Some(WorkflowRemedy::Continue) => {
            ((tr!("继续", "Continue"), StepAction::Continue), Some(stop))
        }
        Some(WorkflowRemedy::RaiseLimit) => (
            (
                tr!("再改一轮", "One more round"),
                StepAction::AllowAnotherRound,
            ),
            Some(stop),
        ),
    }
}

/// What the second button of a waiting step does.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Answer {
    Act(StepAction),
    /// Asks what has to change first.
    SendBack,
}

/// What a drawn row of a run's page does.
#[derive(Debug, Clone)]
enum Target {
    /// The run and the step of an attention card.
    Attention(String, String),
    Thread(String),
    Stop(String),
    Archive(String),
}

#[derive(Live, LiveHook, Widget)]
pub struct WorkflowScreen {
    #[deref]
    view: View,
    #[live]
    icon_done: LiveValue,
    #[live]
    icon_running: LiveValue,
    #[live]
    icon_waiting: LiveValue,
    #[live]
    icon_failed: LiveValue,
    #[live]
    icon_pending: LiveValue,
    #[rust]
    drawn: HashMap<usize, Target>,
    /// The run on the page, so another one starts at its top.
    #[rust]
    shown: Option<String>,
}

fn shown_run(state: &AppState) -> Option<&WorkflowRun> {
    state
        .session()?
        .workflows
        .run(state.work.workflow.as_deref()?)
}

impl Widget for WorkflowScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let Some(run) = scope.data.get::<AppState>().and_then(shown_run) else {
            return;
        };
        let tapped = |item: &WidgetRef| {
            item.as_view()
                .finger_up(actions)
                .is_some_and(|up| up.was_tap())
        };
        let mut intents = Vec::new();
        for (row, item) in self.portal_list(ids!(list)).items_with_actions(actions) {
            match self.drawn.get(&row) {
                Some(Target::Attention(run_id, step_id)) if *run_id == run.id => {
                    let Some(step) = steps(run).find(|step| step.step.id == *step_id) else {
                        continue;
                    };
                    let (main, second) = answers(&step);
                    let act = |action| {
                        AppAction::Work(WorkAction::ActOnStep {
                            run_id: run_id.clone(),
                            step_id: step_id.clone(),
                            action,
                        })
                    };
                    if item.button(ids!(main)).clicked(actions) {
                        intents.push(act(main.1));
                    } else if item.button(ids!(second)).clicked(actions) {
                        intents.extend(second.map(|(_, answer)| match answer {
                            Answer::Act(action) => act(action),
                            Answer::SendBack => AppAction::Work(WorkAction::AskSendBack {
                                run_id: run_id.clone(),
                                step_id: step_id.clone(),
                            }),
                        }));
                    }
                }
                Some(Target::Thread(id)) if tapped(&item) => {
                    intents.push(AppAction::OpenThread(id.clone()))
                }
                Some(Target::Stop(id)) if tapped(&item) => {
                    intents.push(AppAction::Work(WorkAction::AskStopWorkflow(id.clone())));
                }
                Some(Target::Archive(id)) if tapped(&item) => {
                    intents.push(AppAction::Work(WorkAction::ArchiveWorkflow(id.clone())));
                }
                _ => {}
            }
        }
        for intent in intents {
            cx.widget_action(self.widget_uid(), &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let Some(state) = scope.data.get::<AppState>() else {
                continue;
            };
            let run = shown_run(state);
            let parts = parts(run);
            let list = widget.as_portal_list();
            if self.shown != state.work.workflow {
                self.shown.clone_from(&state.work.workflow);
                list.set_first_id_and_scroll(0, 0.0);
            }
            let busy = run.is_none_or(|run| {
                !state.is_ready()
                    || state
                        .session()
                        .is_some_and(|session| session.workflows.changing.contains(&run.id))
            });
            super::keep_in_range(&list, parts.len());
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            self.drawn.clear();
            list.set_item_range(cx, 0, parts.len());
            while let Some(index) = list.next_visible_item(cx) {
                let Some(part) = parts.get(index).copied() else {
                    continue;
                };
                let row = match (part, run) {
                    (Part::Summary, Some(run)) => {
                        let row = list.item(cx, index, live_id!(Summary));
                        fill_summary(cx, &row, run);
                        row
                    }
                    (Part::Attention(position), Some(run)) => {
                        let row = list.item(cx, index, live_id!(Attention));
                        if let Some(step) = steps(run).nth(position) {
                            fill_attention(cx, &row, &step, busy);
                            self.drawn.insert(
                                index,
                                Target::Attention(run.id.clone(), step.step.id.clone()),
                            );
                        }
                        row
                    }
                    (Part::Section, _) => {
                        let row = list.item(cx, index, live_id!(Section));
                        fill_section(cx, &row, tr!("步骤", "Steps"), None);
                        row
                    }
                    (Part::Step(position), Some(run)) => {
                        let row = list.item(cx, index, live_id!(Step));
                        let last = position + 1 == run.template.steps.len();
                        style::place_in_group(cx, &row, position == 0, last);
                        if let Some(step) = steps(run).nth(position) {
                            self.fill_step(cx, &row, &step, position == 0, last);
                            if let Some(id) = step.thread_id() {
                                self.drawn.insert(index, Target::Thread(id.to_owned()));
                            }
                        }
                        row
                    }
                    (Part::Stop | Part::Archive, Some(run)) => {
                        let row = list.item(cx, index, live_id!(Action));
                        let stop = part == Part::Stop;
                        let label = row.label(ids!(text));
                        set_label(
                            cx,
                            &label,
                            if stop {
                                tr!("停止工作流", "Stop the workflow")
                            } else {
                                tr!("移出列表", "Remove from the list")
                            },
                        );
                        let ink = style::rgb(if busy { style::DISABLED } else { style::RED });
                        label.apply_over(cx, live! { draw_text: { color: (ink) } });
                        if !busy {
                            self.drawn.insert(
                                index,
                                if stop {
                                    Target::Stop(run.id.clone())
                                } else {
                                    Target::Archive(run.id.clone())
                                },
                            );
                        }
                        row
                    }
                    (Part::Tail, _) => list.item(cx, index, live_id!(Tail)),
                    _ => {
                        let row = list.item(cx, index, live_id!(Note));
                        set_label(
                            cx,
                            &row.label(ids!(title)),
                            tr!(
                                "这个工作流已不在列表中",
                                "This workflow is no longer listed"
                            ),
                        );
                        set_label(cx, &row.label(ids!(text)), "");
                        row
                    }
                };
                row.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}

fn fill_summary(cx: &mut Cx2d, row: &WidgetRef, run: &WorkflowRun) {
    let (state, color, _) = run_state(run.status);
    set_label(cx, &row.label(ids!(state)), state);
    let color = style::rgb(color);
    row.view(ids!(state_dot))
        .apply_over(cx, live! { draw_bg: { color: (color) } });
    let (done, all) = progress(run);
    set_label(
        cx,
        &row.label(ids!(count)),
        &trf!("{done}/{all} 步", "{done} of {all} steps"),
    );
    fill_bar(cx, row, run);
    let task = run
        .task
        .as_deref()
        .map(str::trim)
        .filter(|task| !task.is_empty());
    row.view(ids!(task_box)).set_visible(cx, task.is_some());
    if let Some(task) = task {
        set_label(cx, &row.label(ids!(task)), &text::cut(task, 400));
    }
    let started = super::ago(run.created_at);
    set_label(
        cx,
        &row.label(ids!(facts)),
        &trf!(
            "{} · {started}启动",
            "{} · started {started}",
            project_name(&run.cwd)
        ),
    );
}

fn fill_attention(cx: &mut Cx2d, row: &WidgetRef, step: &Step, busy: bool) {
    set_label(cx, &row.label(ids!(title)), &text::flat(&step.step.title));
    // A human step asks its question; for an agent's step the reason says what is wrong.
    let reason = step
        .attention
        .map_or("", |attention| attention.reason.trim());
    let (question, reason) = if step.is_human() && !step.step.prompt.trim().is_empty() {
        (step.step.prompt.trim(), "")
    } else {
        (reason, "")
    };
    set_label(cx, &row.label(ids!(question)), &text::cut(question, 500));
    row.view(ids!(reason_box))
        .set_visible(cx, !reason.is_empty());
    set_label(cx, &row.label(ids!(reason)), reason);
    let ((main, _), second) = answers(step);
    let button = row.button(ids!(main));
    set_button(cx, &button, main);
    set_enabled(cx, &button, !busy);
    let button = row.button(ids!(second));
    button.set_visible(cx, second.is_some());
    if let Some((label, _)) = second {
        set_button(cx, &button, label);
        set_enabled(cx, &button, !busy);
    }
}

impl WorkflowScreen {
    fn fill_step(&self, cx: &mut Cx2d, row: &WidgetRef, step: &Step, first: bool, last: bool) {
        let status = step.status();
        let (name, ink) = step_state(status);
        let (icon, color) = match status {
            WorkflowStepStatus::Done => (&self.icon_done, style::GREEN),
            WorkflowStepStatus::Running | WorkflowStepStatus::Queued => {
                (&self.icon_running, style::BLUE)
            }
            WorkflowStepStatus::AwaitingInput
            | WorkflowStepStatus::AwaitingDecision
            | WorkflowStepStatus::Rejected => (&self.icon_waiting, style::ORANGE),
            WorkflowStepStatus::NeedsAttention => (&self.icon_failed, style::RED),
            WorkflowStepStatus::Stopped => (&self.icon_failed, style::GRAY),
            WorkflowStepStatus::Pending | WorkflowStepStatus::AwaitingFix => {
                (&self.icon_pending, style::DISABLED)
            }
        };
        let (icon, color, ink) = (icon.clone(), style::rgb(color), style::rgb(ink));
        row.widget(ids!(mark)).apply_over(
            cx,
            live! { draw_icon: { svg_file: (icon), color: (color) } },
        );
        let (above, below) = (f64::from(!first), f64::from(!last));
        row.apply_over(cx, live! { draw_bg: { above: (above), below: (below) } });
        set_label(cx, &row.label(ids!(title)), &text::flat(&step.step.title));
        let state = row.label(ids!(state));
        set_label(cx, &state, name);
        state.apply_over(cx, live! { draw_text: { color: (ink) } });
        set_label(cx, &row.label(ids!(facts)), &step_facts(step));
        let result = step
            .state
            .and_then(|state| state.result.as_deref())
            .map(crate::render::first_line)
            .map(text::flat)
            .filter(|result| !result.is_empty());
        row.view(ids!(result_box)).set_visible(cx, result.is_some());
        if let Some(result) = result {
            set_label(cx, &row.label(ids!(result)), &text::cut(&result, 110));
        }
        row.view(ids!(chevron))
            .set_visible(cx, step.thread_id().is_some());
    }
}

/// Who does a step, and how often it was started and sent back.
fn step_facts(step: &Step) -> String {
    let who = if step.is_human() {
        tr!("由你决定", "You decide").to_owned()
    } else {
        step.step
            .agent_id
            .clone()
            .unwrap_or_else(|| tr!("智能体", "Agent").to_owned())
    };
    let mut facts = vec![who];
    if let Some(state) = step.state {
        if state.rounds > 1 {
            facts.push(trf!("第 {} 轮", "round {}", state.rounds));
        }
        if state.sent_back == 1 {
            facts.push(tr!("被退回 1 次", "sent back once").to_owned());
        } else if state.sent_back > 1 {
            facts.push(trf!("被退回 {} 次", "sent back {} times", state.sent_back));
        }
    }
    facts.join(" · ")
}

// --- starting a run ---------------------------------------------------------------------------

/// One line of the form.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Field {
    Section(&'static str),
    Template(usize),
    Project,
    Task,
    Note(String),
    Tail,
}

fn fields(session: &Session) -> Vec<Field> {
    let templates = &session.workflows.templates;
    let mut fields = vec![Field::Section(tr!("选择工作流", "Workflow"))];
    if templates.list.is_empty() {
        fields.push(Field::Note(if let Some(error) = &templates.error {
            error.clone()
        } else if templates.loading || !templates.loaded {
            tr!("正在读取电脑上的工作流…", "Reading the workflows on the computer…").to_owned()
        } else {
            tr!(
                "电脑上还没有保存的工作流。在 Arco 桌面版的“工作流”里画一个，再回到这里启动。",
                "No workflow is saved on the computer. Draw one under Workflows in the desktop app, then start it here."
            )
            .to_owned()
        }));
    }
    fields.extend((0..templates.list.len()).map(Field::Template));
    fields.extend([
        Field::Section(tr!("在哪里运行", "Where it runs")),
        Field::Project,
        Field::Section(tr!("任务", "Task")),
        Field::Task,
        Field::Note(
            tr!(
                "会原样交给每一个智能体步骤。",
                "Every agent step receives it as written."
            )
            .to_owned(),
        ),
        Field::Tail,
    ]);
    fields
}

/// The agents of a workflow in the order of its steps, such as "4 steps · claude → codex → you".
fn template_facts(template: &WorkflowTemplate) -> String {
    let who: Vec<&str> = template
        .steps
        .iter()
        .map(|step| match step.agent_id.as_deref() {
            Some(agent) => agent,
            None => tr!("人工", "you"),
        })
        .collect();
    let count = who.len();
    if count == 1 {
        trf!("1 步 · {}", "1 step · {}", who.join(" → "))
    } else {
        trf!("{count} 步 · {}", "{count} steps · {}", who.join(" → "))
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct NewWorkflowScreen {
    #[deref]
    view: View,
    /// What each drawn row chooses.
    #[rust]
    drawn: HashMap<usize, WorkAction>,
    /// The opening of the form its field was filled for.
    #[rust]
    filled: u64,
}

impl Widget for NewWorkflowScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let list = self.portal_list(ids!(list));
        let mut intents = Vec::new();
        for (row, _) in super::tapped_rows(&list, actions) {
            intents.extend(self.drawn.get(&row).cloned());
        }
        for (_, item) in list.items_with_actions(actions) {
            if let Some(task) = item.text_input(ids!(task)).changed(actions)
                && let Some(state) = scope.data.get_mut::<AppState>()
            {
                state.work.workflow_form.task = task;
            }
        }
        if self.button(ids!(start)).clicked(actions) {
            intents.push(WorkAction::StartWorkflow);
        }
        for intent in intents {
            cx.widget_action(self.widget_uid(), &scope.path, AppAction::Work(intent));
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        if let Some(state) = scope.data.get::<AppState>()
            && let Some(session) = state.session()
        {
            let start = self.button(ids!(start));
            let starting = session.workflows.starting;
            set_button(
                cx,
                &start,
                if starting {
                    tr!("正在启动…", "Starting…")
                } else {
                    tr!("启动", "Start")
                },
            );
            let form = &state.work.workflow_form;
            set_enabled(
                cx,
                &start,
                state.is_ready() && !starting && form.template.is_some() && form.project.is_some(),
            );
        }
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let Some(state) = scope.data.get::<AppState>() else {
                continue;
            };
            let Some(session) = state.session() else {
                continue;
            };
            let form = &state.work.workflow_form;
            let fields = fields(session);
            let list = widget.as_portal_list();
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            self.drawn.clear();
            list.set_item_range(cx, 0, fields.len());
            while let Some(index) = list.next_visible_item(cx) {
                let Some(field) = fields.get(index) else {
                    continue;
                };
                let row = match field {
                    Field::Section(title) => {
                        let row = list.item(cx, index, live_id!(Section));
                        fill_section(cx, &row, title, None);
                        row
                    }
                    Field::Template(position) => {
                        let row = list.item(cx, index, live_id!(Template));
                        let templates = &session.workflows.templates.list;
                        style::place_in_group(
                            cx,
                            &row,
                            *position == 0,
                            position + 1 == templates.len(),
                        );
                        let template = &templates[*position];
                        set_label(cx, &row.label(ids!(title)), &text::flat(&template.name));
                        set_label(cx, &row.label(ids!(facts)), &template_facts(template));
                        let chosen = form.template.as_deref() == Some(template.id.as_str());
                        row.view(ids!(check)).set_visible(cx, chosen);
                        self.drawn
                            .insert(index, WorkAction::ChooseTemplate(template.id.clone()));
                        row
                    }
                    Field::Project => {
                        let row = list.item(cx, index, live_id!(Project));
                        set_label(cx, &row.label(ids!(name)), tr!("项目", "Project"));
                        let project = form
                            .project
                            .as_deref()
                            .map_or(tr!("未选择", "None"), project_name);
                        set_label(cx, &row.label(ids!(value)), project);
                        self.drawn.insert(index, WorkAction::PickWorkflowProject);
                        row
                    }
                    Field::Task => {
                        let row = list.item(cx, index, live_id!(Task));
                        let input = row.text_input(ids!(task));
                        style::set_placeholder(
                            cx,
                            &input,
                            tr!("说明要完成的事，可以留空", "What should get done? Optional"),
                        );
                        if self.filled != form.opened {
                            self.filled = form.opened;
                            input.set_text(cx, &form.task);
                        }
                        row
                    }
                    Field::Note(text) => {
                        let row = list.item(cx, index, live_id!(Note));
                        set_label(cx, &row.label(ids!(text)), text);
                        row
                    }
                    Field::Tail => list.item(cx, index, live_id!(Tail)),
                };
                row.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(status: &str, states: &[(&str, &str)], remedy: &str) -> WorkflowRun {
        serde_json::from_value(serde_json::json!({
            "id": "r", "cwd": "C:/work/app", "task": "Fix it", "status": status, "archived": false,
            "createdAt": 1, "updatedAt": 1, "sendBacks": {},
            "template": { "id": "t", "name": "Review", "updatedAt": 1, "steps": [
                { "id": "build", "title": "Build", "kind": "agent", "prompt": "", "agentId": "codex" },
                { "id": "accept", "title": "Accept", "kind": "human", "prompt": "Good?", "sendBack": ["build"] }
            ] },
            "steps": states.iter().map(|(id, status)| serde_json::json!({
                "stepId": id, "status": status, "threadId": null, "cwd": null, "rounds": 2, "sentBack": 1,
                "sendBackUsed": 0, "feedback": [], "result": null
            })).collect::<Vec<_>>(),
            "attention": if remedy.is_empty() { serde_json::json!([]) } else {
                serde_json::json!([{ "stepId": "accept", "reason": "Waits", "remedy": remedy }])
            }
        }))
        .unwrap()
    }

    #[test]
    fn a_waiting_run_shows_what_to_do_before_its_steps() {
        // A host reports a step waiting for the user without any attention entry.
        let waiting = run(
            "needs_attention",
            &[("build", "done"), ("accept", "awaiting_decision")],
            "",
        );
        assert_eq!(
            parts(Some(&waiting)),
            [
                Part::Summary,
                Part::Attention(1),
                Part::Section,
                Part::Step(0),
                Part::Step(1),
                Part::Stop,
                Part::Tail
            ]
        );
        let step = steps(&waiting).nth(1).unwrap();
        let (main, second) = answers(&step);
        assert_eq!(main.1, StepAction::Approve);
        assert_eq!(second.unwrap().1, Answer::SendBack);
        assert_eq!(current_step(&waiting).unwrap().step.id, "accept");

        // A review it could not read pauses the step for a decision, with an entry that says why.
        let unread = run(
            "needs_attention",
            &[("accept", "needs_attention")],
            "decide",
        );
        assert_eq!(parts(Some(&unread))[1], Part::Attention(1));
        assert_eq!(
            answers(&steps(&unread).nth(1).unwrap()).0.1,
            StepAction::Approve
        );

        let done = run("done", &[("build", "done"), ("accept", "done")], "");
        assert_eq!(parts(Some(&done))[4], Part::Archive);
        assert_eq!(parts(None), [Part::Gone]);
    }

    #[test]
    fn a_paused_step_goes_on_or_gets_another_round() {
        for (remedy, action) in [
            ("continue", StepAction::Continue),
            ("raise_limit", StepAction::AllowAnotherRound),
        ] {
            let paused = run("needs_attention", &[("accept", "needs_attention")], remedy);
            let step = steps(&paused).nth(1).unwrap();
            let (main, second) = answers(&step);
            assert_eq!(main.1, action);
            assert_eq!(second.unwrap().1, Answer::Act(StepAction::Stop));
        }
    }

    #[test]
    fn a_step_says_who_does_it_and_how_often() {
        let run = run("running", &[("build", "running")], "");
        assert_eq!(
            step_facts(&steps(&run).next().unwrap()),
            "codex · 第 2 轮 · 被退回 1 次"
        );
        assert_eq!(template_facts(&run.template), "2 步 · codex → 人工");
    }
}
