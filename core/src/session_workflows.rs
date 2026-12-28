//! The session's requests about workflows: listing the runs, deciding at a human step, going on
//! after an error, stopping, and starting a run from a template. A child of `session`, like
//! `session_work.rs`; the answers land in [`Workflows`].

use arco_proto::rpc::{
    MAX_SEND_BACK_LIMIT, WorkflowArchiveParams, WorkflowDecideParams, WorkflowDecision,
    WorkflowRunIdParams, WorkflowRunsParams, WorkflowSetLimitParams, WorkflowStartParams,
    WorkflowStepParams,
};

use super::*;
use crate::{
    workbench::{WorkKind, WorkReply},
    workflows::{WORKFLOW_PAGE, Workflows, steps},
};

/// What a reply of this module answers.
#[derive(Debug, Clone)]
pub(super) enum FlowPending {
    Page {
        generation: u64,
        before: Option<String>,
    },
    Templates,
    /// A change to a run, which answers with the run as it is after it.
    Change {
        run_id: String,
    },
    Start,
}

/// What the user does about a step that waits or runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepAction {
    /// A human step passes.
    Approve,
    /// The work goes back, with what the user says about it.
    SendBack(String),
    /// The step's conversation goes on after an error, a stop or a restart.
    Continue,
    /// The step may send work back once more.
    AllowAnotherRound,
    Stop,
}

impl Session {
    fn flow_request<P: Serialize>(
        &mut self,
        method: &str,
        params: &P,
        kind: WorkKind,
        pending: FlowPending,
    ) {
        self.request(
            method,
            params,
            ReplyKind::Work(kind),
            Pending::Flow(pending),
        );
        self.touch();
    }

    /// Lists the runs of one project, or of all, from the newest. The runs shown for the same
    /// project before stay until the answer.
    pub fn show_workflows(&mut self, project: Option<String>) {
        if self.workflows.project != project {
            let old = std::mem::take(&mut self.workflows);
            self.workflows = Workflows {
                project,
                templates: old.templates,
                changing: old.changing,
                starting: old.starting,
                started: old.started,
                generation: old.generation,
                ..Default::default()
            };
        }
        self.workflows_page(None);
    }

    pub fn refresh_workflows(&mut self) {
        self.workflows_page(None);
    }

    pub fn more_workflows(&mut self) {
        if self.workflows.loading {
            return;
        }
        if let Some(before) = self.workflows.next_before.clone() {
            self.workflows_page(Some(before));
        }
    }

    fn workflows_page(&mut self, before: Option<String>) {
        let online = self.ready().is_ok();
        let view = &mut self.workflows;
        view.generation += 1;
        view.loading = online;
        view.error = (!online).then(|| Refusal::Offline.to_string());
        if !online {
            self.touch();
            return;
        }
        let params = WorkflowRunsParams {
            project_path: view.project.clone(),
            include_archived: None,
            before_id: before.clone(),
            limit: Some(WORKFLOW_PAGE),
        };
        let generation = view.generation;
        self.flow_request(
            "workflows.list",
            &params,
            WorkKind::Workflows,
            FlowPending::Page { generation, before },
        );
    }

    /// After a reconnect: what the page shows may be behind.
    pub(super) fn retry_workflows(&mut self) {
        if self.workflows.loaded || self.workflows.error.is_some() {
            self.workflows_page(None);
        }
    }

    fn change_workflow<P: Serialize>(
        &mut self,
        method: &str,
        run_id: &str,
        params: &P,
    ) -> Result<(), Refusal> {
        self.ready()?;
        if !self.workflows.changing.insert(run_id.to_owned()) {
            return Err(Refusal::Busy);
        }
        self.flow_request(
            method,
            params,
            WorkKind::Workflow,
            FlowPending::Change {
                run_id: run_id.to_owned(),
            },
        );
        Ok(())
    }

    /// Acts on one step of a run. The step must still offer it as last reported.
    pub fn act_on_step(
        &mut self,
        run_id: &str,
        step_id: &str,
        action: StepAction,
    ) -> Result<(), Refusal> {
        let run = self.workflows.run(run_id).ok_or(Refusal::NotPending)?;
        let limit = steps(run)
            .find(|step| step.step.id == step_id)
            .ok_or(Refusal::NotPending)?
            .step
            .send_back_limit;
        let (run_id, step_id) = (run_id.to_owned(), step_id.to_owned());
        let step = || WorkflowStepParams {
            run_id: run_id.clone(),
            step_id: step_id.clone(),
        };
        let decide = |decision, note: Option<String>| WorkflowDecideParams {
            run_id: run_id.clone(),
            step_id: step_id.clone(),
            decision,
            note,
        };
        match action {
            StepAction::Approve => self.change_workflow(
                "workflows.decide",
                &run_id,
                &decide(WorkflowDecision::Approve, None),
            ),
            StepAction::SendBack(note) => {
                let note = note.trim();
                if note.is_empty() {
                    return Err(Refusal::Empty);
                }
                self.change_workflow(
                    "workflows.decide",
                    &run_id,
                    &decide(WorkflowDecision::SendBack, Some(note.to_owned())),
                )
            }
            StepAction::Continue => self.change_workflow("workflows.resume", &run_id, &step()),
            StepAction::Stop => self.change_workflow("workflows.stopStep", &run_id, &step()),
            StepAction::AllowAnotherRound => {
                let params = WorkflowSetLimitParams {
                    run_id: run_id.clone(),
                    step_id: step_id.clone(),
                    limit: (limit + 1).min(MAX_SEND_BACK_LIMIT),
                };
                self.change_workflow("workflows.setLimit", &run_id, &params)
            }
        }
    }

    /// Stops every running step of a run.
    pub fn stop_workflow(&mut self, run_id: &str) -> Result<(), Refusal> {
        let params = WorkflowRunIdParams {
            run_id: run_id.to_owned(),
        };
        self.change_workflow("workflows.stop", run_id, &params)
    }

    /// Takes a run off the list. Its conversations stay.
    pub fn archive_workflow(&mut self, run_id: &str) -> Result<(), Refusal> {
        let params = WorkflowArchiveParams {
            run_id: run_id.to_owned(),
            archived: true,
        };
        self.change_workflow("workflows.archive", run_id, &params)
    }

    /// Reads the workflows saved on the computer.
    pub fn load_workflow_templates(&mut self) {
        let online = self.ready().is_ok();
        let templates = &mut self.workflows.templates;
        if templates.loading {
            return;
        }
        templates.loading = online;
        templates.error = (!online).then(|| Refusal::Offline.to_string());
        if online {
            self.flow_request(
                "workflows.templates",
                &Empty {},
                WorkKind::WorkflowTemplates,
                FlowPending::Templates,
            );
        } else {
            self.touch();
        }
    }

    /// Starts a run of a template in a project. `task` goes to every agent step. The host starts
    /// nothing when the template changed since it was read here.
    pub fn start_workflow(
        &mut self,
        template_id: &str,
        cwd: &str,
        task: &str,
    ) -> Result<(), Refusal> {
        self.ready()?;
        if self.workflows.starting {
            return Err(Refusal::Busy);
        }
        let template = self
            .workflows
            .templates
            .list
            .iter()
            .find(|template| template.id == template_id)
            .ok_or(Refusal::UnknownOption)?;
        let task = task.trim();
        let params = WorkflowStartParams {
            template_id: template_id.to_owned(),
            template_updated_at: Some(template.updated_at),
            cwd: cwd.to_owned(),
            task: (!task.is_empty()).then(|| task.to_owned()),
            isolate_parallel: None,
        };
        self.workflows.starting = true;
        self.flow_request(
            "workflows.start",
            &params,
            WorkKind::Workflow,
            FlowPending::Start,
        );
        Ok(())
    }

    /// The run the last [`Self::start_workflow`] created, once.
    pub fn take_started_workflow(&mut self) -> Option<String> {
        self.workflows.started.take()
    }

    pub(super) fn on_workflow_reply(
        &mut self,
        pending: FlowPending,
        result: Result<Reply, Failure>,
    ) {
        let reply = match result {
            Ok(Reply::Work(reply)) => Ok(*reply),
            Ok(_) => Err(Failure::Malformed("workflows".into())),
            Err(failure) => Err(failure),
        };
        match pending {
            FlowPending::Page { generation, before } => {
                let view = &mut self.workflows;
                if view.generation != generation {
                    return;
                }
                view.loading = false;
                match reply {
                    Ok(WorkReply::Workflows(page)) => {
                        view.loaded = true;
                        view.add_page(page, before.as_deref());
                    }
                    Err(failure) => view.error = Some(unsupported(&failure)),
                    Ok(_) => {}
                }
            }
            FlowPending::Templates => {
                let templates = &mut self.workflows.templates;
                templates.loading = false;
                match reply {
                    Ok(WorkReply::WorkflowTemplates(list)) => {
                        templates.loaded = true;
                        templates.list = list;
                    }
                    Err(failure) => templates.error = Some(unsupported(&failure)),
                    Ok(_) => {}
                }
            }
            FlowPending::Change { run_id } => {
                self.workflows.changing.remove(&run_id);
                match reply {
                    Ok(WorkReply::Workflow(run)) => self.workflows.upsert(*run),
                    Err(failure) => {
                        self.notify(
                            NoticeKind::Error,
                            trf!(
                                "没能更改工作流：{failure}",
                                "Could not change the workflow: {failure}"
                            ),
                        );
                        // Someone else may have acted first: show how the run stands now.
                        self.refresh_workflows();
                    }
                    Ok(_) => {}
                }
            }
            FlowPending::Start => {
                self.workflows.starting = false;
                match reply {
                    Ok(WorkReply::Workflow(run)) => {
                        self.workflows.started = Some(run.id.clone());
                        self.workflows.upsert(*run);
                    }
                    Err(failure) => {
                        let lost = failure.is_uncertain();
                        self.notify(
                            NoticeKind::Error,
                            if lost {
                                tr!(
                                    "没有收到启动结果，请先在列表里确认，再决定是否重新启动。",
                                    "The answer to the start was lost. Check the list before starting it again."
                                )
                                .to_owned()
                            } else {
                                trf!("没能启动工作流：{failure}", "Could not start the workflow: {failure}")
                            },
                        );
                        self.load_workflow_templates();
                    }
                    Ok(_) => {}
                }
            }
        }
        self.touch();
    }
}

fn unsupported(failure: &Failure) -> String {
    match failure.code() {
        Some(ErrorCode::NotFound) => tr!(
            "这台电脑上的 Arco 还不支持工作流，请先更新它。",
            "Arco on this computer does not support workflows yet. Update it first."
        )
        .to_owned(),
        _ => failure.to_string(),
    }
}

#[cfg(test)]
#[path = "session_workflows_tests.rs"]
mod tests;
