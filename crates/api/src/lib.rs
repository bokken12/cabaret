//! What frontends ask of the core, and what it answers: a JSON object each way, whose types are
//! written out for TypeScript by [`typescript`].

mod action;
mod typescript;

use std::collections::BTreeSet;

pub use action::{Action, Create, Done, Perform, PerformHere, Performed, WorkspaceAction};
use cabaret_lib::{
    Cabaret, ChangeAt, ChangeId, Concerns, Detail, DiffView, Diffed, Files, Identity, Latest, OpenChanges, RepoPath,
    Result, RevisionId,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use ts_rs::TS;
pub use typescript::typescript;

/// Something asked of the core.
trait Call: DeserializeOwned + TS + 'static {
    type Response: Serialize + TS + 'static;

    fn answer(self, cabaret: &Cabaret) -> Result<Self::Response>;

    /// Whether answering changed anything, which origin is then to hear of.
    fn wrote(_: &Self::Response) -> bool { false }
}

/// The JSON a call was answered with.
#[derive(Debug)]
pub struct Answer {
    pub json: String,
    pub wrote: bool,
}

#[derive(Debug)]
pub enum Failure {
    /// Nothing the UI built with this asks.
    Malformed(String),
    Failed(cabaret_lib::Error),
}

fn answer_as<C: Call>(cabaret: &Cabaret, body: &str) -> std::result::Result<Answer, Failure> {
    let call: C = serde_json::from_str(body).map_err(|error| Failure::Malformed(error.to_string()))?;
    let response = call.answer(cabaret).map_err(Failure::Failed)?;
    let json = serde_json::to_string(&response).expect("responses have only string keys");
    Ok(Answer { json, wrote: C::wrote(&response) })
}

/// The calls there are, by the name each is asked under.
macro_rules! calls {
    ($answer:ident, $declare:ident: $($name:literal => $call:ty),* $(,)?) => {
        fn $answer(cabaret: &Cabaret, name: &str, body: &str) -> Option<std::result::Result<Answer, Failure>> {
            match name {
                $($name => Some(answer_as::<$call>(cabaret, body)),)*
                _ => None,
            }
        }

        fn $declare(declarations: &mut typescript::Declarations) {
            $(declarations.call::<$call>($name);)*
        }
    };
}

calls! { answer_anywhere, declare_anywhere:
    "change" => GetChange,
    "changes" => GetChanges,
    "concerns" => GetConcerns,
    "create" => Create,
    "diff" => GetDiff,
    "files" => GetFiles,
    "latest" => GetLatest,
    "people" => GetPeople,
    "perform" => Perform,
}

// Those that need the asker to be on this device.
calls! { answer_here_alone, declare_here_alone:
    "performHere" => PerformHere,
}

fn unknown(name: &str) -> std::result::Result<Answer, Failure> {
    Err(Failure::Malformed(format!("nothing is called {name}")))
}

/// Answer the call `name` makes with `body`, as whoever `cabaret` acts as, wherever they are.
pub fn answer(cabaret: &Cabaret, name: &str, body: &str) -> std::result::Result<Answer, Failure> {
    answer_anywhere(cabaret, name, body).unwrap_or_else(|| unknown(name))
}

/// [`answer`] someone on this device, who may also act on its workspaces.
pub fn answer_here(cabaret: &Cabaret, name: &str, body: &str) -> std::result::Result<Answer, Failure> {
    answer_here_alone(cabaret, name, body).unwrap_or_else(|| answer(cabaret, name, body))
}

fn declare(declarations: &mut typescript::Declarations) {
    declare_anywhere(declarations);
    declare_here_alone(declarations);
}

/// The changes that concern the viewer.
#[derive(Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct GetConcerns {}

impl Call for GetConcerns {
    type Response = Concerns;

    fn answer(self, cabaret: &Cabaret) -> Result<Concerns> { cabaret.concerns() }
}

/// Every open change.
#[derive(Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct GetChanges {}

impl Call for GetChanges {
    type Response = OpenChanges;

    fn answer(self, cabaret: &Cabaret) -> Result<OpenChanges> { cabaret.open_changes() }
}

/// Whether what was read of `change`, or of every change, is still as it was. Pages ask often.
#[derive(Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct GetLatest {
    pub change: Option<ChangeId>,
}

impl Call for GetLatest {
    type Response = Latest;

    fn answer(self, cabaret: &Cabaret) -> Result<Latest> { cabaret.latest(self.change.as_deref()) }
}

/// `change` as it now is, or as the land that the commit `land` made left it.
#[derive(Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct GetChange {
    pub change: ChangeId,
    pub land: Option<RevisionId>,
}

impl Call for GetChange {
    type Response = Detail;

    fn answer(self, cabaret: &Cabaret) -> Result<Detail> {
        cabaret.detail(ChangeAt { change: &self.change, land: self.land })
    }
}

/// The files `view` diffs of what [`GetChange`] has.
#[derive(Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct GetFiles {
    pub change: ChangeId,
    pub land: Option<RevisionId>,
    pub view: DiffView,
}

impl Call for GetFiles {
    type Response = Files;

    fn answer(self, cabaret: &Cabaret) -> Result<Files> {
        cabaret.files(ChangeAt { change: &self.change, land: self.land }, self.view)
    }
}

/// How `view` diffs some files of what [`GetChange`] has, those that it does.
#[derive(Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct GetDiff {
    pub change: ChangeId,
    pub land: Option<RevisionId>,
    pub view: DiffView,
    pub paths: Vec<RepoPath>,
}

impl Call for GetDiff {
    type Response = Diffed;

    fn answer(self, cabaret: &Cabaret) -> Result<Diffed> {
        cabaret.diffed(ChangeAt { change: &self.change, land: self.land }, self.view, &self.paths)
    }
}

/// Everyone who has had a part in a change.
#[derive(Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct GetPeople {}

impl Call for GetPeople {
    type Response = BTreeSet<Identity>;

    fn answer(self, cabaret: &Cabaret) -> Result<BTreeSet<Identity>> { cabaret.people() }
}
