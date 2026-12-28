//! What the phone keeps of the computer's workflows: the runs a page lists, and the templates a
//! new run can start from. [`Session`](crate::session::Session) sends the requests and applies
//! the host's `workflows.updated` events; a run always comes whole, as the protocol defines it.

use std::collections::HashSet;

use arco_proto::rpc::{
    WorkflowAttention, WorkflowRun, WorkflowRunStatus, WorkflowStep, WorkflowStepKind,
    WorkflowStepState, WorkflowStepStatus, WorkflowTemplate,
};
use serde_json::Value;

use crate::rpc::Failure;

/// Runs one page asks for.
pub const WORKFLOW_PAGE: u32 = 20;

#[derive(Debug, Clone, Default)]
pub struct Workflows {
    /// Only this project's runs, when the list opened from its page.
    pub project: Option<String>,
    /// Newest first.
    pub runs: Vec<WorkflowRun>,
    /// The first page arrived.
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub templates: Templates,
    /// Runs with a change of this phone on its way. Another change to the same run waits.
    pub changing: HashSet<String>,
    /// A start waits for its answer.
    pub starting: bool,
    /// The run a start of this phone created, once.
    pub(crate) started: Option<String>,
    pub(crate) next_before: Option<String>,
    pub(crate) generation: u64,
}

/// The workflows saved on the computer.
#[derive(Debug, Clone, Default)]
pub struct Templates {
    pub list: Vec<WorkflowTemplate>,
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
}

/// One answer of `workflows.list`.
#[derive(Debug, Clone)]
pub struct WorkflowPage {
    pub(crate) runs: Vec<WorkflowRun>,
    pub(crate) next_before: Option<String>,
}

impl WorkflowPage {
    /// Runs one by one: a run with a state this build does not know is left out instead of
    /// failing the page.
    pub(crate) fn read(data: Value) -> Result<Self, Failure> {
        let Value::Object(mut data) = data else {
            return Err(Failure::Malformed("workflows.list".into()));
        };
        let Some(Value::Array(runs)) = data.remove("runs") else {
            return Err(Failure::Malformed("workflows.list".into()));
        };
        Ok(Self {
            runs: runs
                .into_iter()
                .filter_map(|run| serde_json::from_value(run).ok())
                .collect(),
            next_before: data
                .get("nextBefore")
                .and_then(Value::as_str)
                .filter(|next| !next.is_empty())
                .map(str::to_owned),
        })
    }
}

impl Workflows {
    pub fn run(&self, id: &str) -> Option<&WorkflowRun> {
        self.runs.iter().find(|run| run.id == id)
    }

    pub fn has_more(&self) -> bool {
        self.next_before.is_some()
    }

    /// Runs with a step that waits for the user.
    pub fn waiting(&self) -> usize {
        self.runs
            .iter()
            .filter(|run| run.status == WorkflowRunStatus::NeedsAttention)
            .count()
    }

    fn lists(&self, run: &WorkflowRun) -> bool {
        !run.archived
            && self
                .project
                .as_deref()
                .is_none_or(|project| run.cwd == project)
    }

    /// Adds a page: the first replaces the list, a later one goes to its end.
    pub(crate) fn add_page(&mut self, page: WorkflowPage, before: Option<&str>) {
        if before.is_none() {
            self.runs.clear();
        }
        for run in page.runs {
            if self.lists(&run) && self.run(&run.id).is_none() {
                self.runs.push(run);
            }
        }
        // A host that repeats the cursor would page forever.
        self.next_before = page
            .next_before
            .filter(|next| Some(next.as_str()) != before);
    }

    /// A run as it is now, from an event or the answer to a change. Archived ones leave the list.
    pub(crate) fn upsert(&mut self, run: WorkflowRun) {
        let known = self.runs.iter().position(|listed| listed.id == run.id);
        match (known, self.lists(&run)) {
            // An event can overtake the answer to a change; the later state stays.
            (Some(at), true) if self.runs[at].updated_at <= run.updated_at => self.runs[at] = run,
            (Some(_), true) => {}
            (Some(at), false) => {
                self.runs.remove(at);
            }
            (None, true) => {
                let at = self
                    .runs
                    .partition_point(|listed| listed.created_at > run.created_at);
                self.runs.insert(at, run);
            }
            (None, false) => {}
        }
    }
}

/// A step of a run: what the template says about it and where it stands.
#[derive(Debug, Clone, Copy)]
pub struct Step<'a> {
    pub step: &'a WorkflowStep,
    pub state: Option<&'a WorkflowStepState>,
    pub attention: Option<&'a WorkflowAttention>,
}

impl Step<'_> {
    pub fn status(&self) -> WorkflowStepStatus {
        self.state
            .map_or(WorkflowStepStatus::Pending, |state| state.status)
    }

    pub fn is_human(&self) -> bool {
        self.step.kind == WorkflowStepKind::Human
    }

    /// The conversation the step works in.
    pub fn thread_id(&self) -> Option<&str> {
        self.state.and_then(|state| state.thread_id.as_deref())
    }
}

/// The steps of a run in the order its template lists them.
pub fn steps(run: &WorkflowRun) -> impl Iterator<Item = Step<'_>> {
    run.template.steps.iter().map(|step| Step {
        step,
        state: run.steps.iter().find(|state| state.step_id == step.id),
        attention: run.attention.iter().find(|one| one.step_id == step.id),
    })
}

/// How many steps of a run are done, and how many it has.
pub fn progress(run: &WorkflowRun) -> (usize, usize) {
    let done = steps(run)
        .filter(|step| step.status() == WorkflowStepStatus::Done)
        .count();
    (done, run.template.steps.len())
}
