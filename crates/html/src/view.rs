//! What the web UI shows, and the URL of each: a URL is parsed into a [`View`] and a view links
//! by its [`View::href`], so the two cannot drift apart.

use cabaret_lib::{
    Cabaret, ChangeAt, ChangeId, ChangeIdRef, ChangedFile, DiffView, HomeSection, RepoPath, Result, RevisionId, Route,
};
use form_urlencoded::Serializer;

use crate::command;

const SECTIONS: [(HomeSection, &str); 3] =
    [(HomeSection::Inbox, "inbox"), (HomeSection::Outbox, "outbox"), (HomeSection::Workspaces, "workspaces")];

const DIFF_VIEWS: [(DiffView, &str); 3] =
    [(DiffView::Diff, "diff"), (DiffView::Review, "review"), (DiffView::Workspace, "workspace")];

fn named<T: Copy + PartialEq>(names: &[(T, &'static str)], value: T) -> &'static str {
    names.iter().find(|(named, _)| *named == value).expect("every value is named").1
}

fn parsed<T: Copy>(names: &[(T, &'static str)], name: &str) -> Option<T> {
    names.iter().find(|(_, named)| *named == name).map(|(value, _)| *value)
}

/// What of a change its page opens to edit where it shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Title,
    Description,
    /// Another parent, yet to be chosen: the changes there are to choose from take reading them all, so
    /// a page has them only once asked.
    Parent,
}

const FIELDS: [(Field, &str); 3] =
    [(Field::Title, "title"), (Field::Description, "description"), (Field::Parent, "parent")];

impl Field {
    /// As forms and URLs name it.
    pub fn name(self) -> &'static str { named(&FIELDS, self) }
}

/// Which way to step from a change to one next to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toward {
    Parents,
    Children,
}

const TOWARD: [(Toward, &str); 2] = [(Toward::Parents, "parents"), (Toward::Children, "children")];

impl Toward {
    /// Where it leads, as pages and URLs name it.
    pub fn name(self) -> &'static str { named(&TOWARD, self) }
}

/// What a browser asks before acting, where an editor has pickers of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// The title of a change to create off trunk.
    Create,
    /// The title of a change to create as a child of this one.
    CreateChild(ChangeId),
    /// The title of a change to create between this one and its parents.
    CreateParent(ChangeId),
    /// Which owner of this change to remove.
    RemoveOwner(ChangeId),
    /// Which parent of this change to remove.
    RemoveParent(ChangeId),
    /// Which change next to this one to go to: to the files `view` diffs, or else to its page. Leads
    /// straight there when there is only one.
    Step { change: ChangeId, toward: Toward, view: Option<DiffView> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    Page(Route),
    /// `change`'s page with `field` open to edit where it stands.
    Edit {
        change: ChangeId,
        field: Field,
    },
    /// The diffs of `paths` among the files `change`'s `view` diffs, all of them when empty; of
    /// the change as it now is, or as the land that the commit `land` made left it.
    Diff {
        change: ChangeId,
        land: Option<RevisionId>,
        view: DiffView,
        paths: Vec<RepoPath>,
    },
    /// The diffs of every file under `folder` among those [`Self::Diff`] picks from. A folder of
    /// many files is named rather than spelled out, since servers refuse long URLs.
    Folder {
        change: ChangeId,
        land: Option<RevisionId>,
        view: DiffView,
        folder: RepoPath,
    },
    /// The line numbered `line`, from one, of the file `change` has at `path`: editors open the
    /// file there, and a page has its diff.
    Line {
        change: ChangeId,
        path: RepoPath,
        line: u32,
    },
    Ask(Ask),
}

impl View {
    /// `change` as it now is.
    pub fn show(change: &ChangeIdRef) -> Self { Self::Page(Route::Show { change: change.to_owned(), land: None }) }

    /// The files `at`'s `view` diffs.
    pub fn files(at: ChangeAt<'_>, view: DiffView) -> Self {
        Self::Page(Route::Files { view, change: at.change.to_owned(), land: at.land })
    }

    /// The diffs of `files`, as `at`'s `view` has them.
    pub fn diff<'a>(at: ChangeAt<'_>, view: DiffView, files: impl IntoIterator<Item = &'a ChangedFile>) -> Self {
        // Both ends of a rename, which is only seen as one with its source in view.
        let paths = files.into_iter().flat_map(ChangedFile::paths).cloned().collect();
        Self::Diff { change: at.change.to_owned(), land: at.land, view, paths }
    }

    /// The page this shows, or shows opened to edit; none for the rest, which are no page of the core's.
    pub fn route(&self) -> Option<Route> {
        match self {
            Self::Page(route) => Some(route.clone()),
            Self::Edit { change, .. } => Some(Route::Show { change: change.clone(), land: None }),
            Self::Diff { .. } | Self::Folder { .. } | Self::Line { .. } | Self::Ask(_) => None,
        }
    }

    /// The view an [`Self::href`] leads to.
    pub fn from_href(href: &str) -> Option<Self> {
        let (path, query) = href.split_once('?').unwrap_or((href, ""));
        Self::parse(path, query)
    }

    /// The view `path` and `query` name, if any. A change is named in the query, since its id
    /// may hold slashes.
    pub fn parse(path: &str, query: &str) -> Option<Self> {
        let mut params: Vec<(String, String)> = form_urlencoded::parse(query.as_bytes()).into_owned().collect();
        // The values of a parameter, taken so that what is left over is what the view does not know.
        let mut take = |name: &str| -> Vec<String> {
            let (taken, rest) = std::mem::take(&mut params).into_iter().partition(|(param, _)| param == name);
            params = rest;
            taken.into_iter().map(|(_, value)| value).collect()
        };
        let one = |values: Vec<String>| -> Option<String> { <[String; 1]>::try_from(values).ok().map(|[value]| value) };
        // The land a change is shown as left by, when the URL names one.
        let land = |values: Vec<String>| -> Option<Option<RevisionId>> {
            match values.is_empty() {
                true => Some(None),
                false => Some(Some(one(values)?.parse().ok()?)),
            }
        };
        let view = match path {
            "/" => Self::Page(Route::Home { section: HomeSection::Inbox }),
            "/home" => Self::Page(Route::Home { section: parsed(&SECTIONS, &one(take("section"))?)? }),
            "/change" => Self::Page(Route::Show { change: one(take("id"))?.parse().ok()?, land: land(take("land"))? }),
            "/files" => Self::Page(Route::Files {
                change: one(take("change"))?.parse().ok()?,
                land: land(take("land"))?,
                view: parsed(&DIFF_VIEWS, &one(take("view"))?)?,
            }),
            "/edit" => {
                Self::Edit { change: one(take("change"))?.parse().ok()?, field: parsed(&FIELDS, &one(take("field"))?)? }
            }
            "/diff" => Self::Diff {
                change: one(take("change"))?.parse().ok()?,
                land: land(take("land"))?,
                view: parsed(&DIFF_VIEWS, &one(take("view"))?)?,
                paths: take("path").iter().map(|path| path.parse().ok()).collect::<Option<_>>()?,
            },
            "/folder" => Self::Folder {
                change: one(take("change"))?.parse().ok()?,
                land: land(take("land"))?,
                view: parsed(&DIFF_VIEWS, &one(take("view"))?)?,
                folder: one(take("path"))?.parse().ok()?,
            },
            "/line" => Self::Line {
                change: one(take("change"))?.parse().ok()?,
                path: one(take("path"))?.parse().ok()?,
                line: one(take("line"))?.parse().ok()?,
            },
            "/create" => Self::Ask(Ask::Create),
            "/create-child" => Self::Ask(Ask::CreateChild(one(take("of"))?.parse().ok()?)),
            "/create-parent" => Self::Ask(Ask::CreateParent(one(take("of"))?.parse().ok()?)),
            "/remove-owner" => Self::Ask(Ask::RemoveOwner(one(take("of"))?.parse().ok()?)),
            "/remove-parent" => Self::Ask(Ask::RemoveParent(one(take("of"))?.parse().ok()?)),
            "/step" => Self::Ask(Ask::Step {
                change: one(take("of"))?.parse().ok()?,
                toward: parsed(&TOWARD, &one(take("to"))?)?,
                view: match take("view") {
                    view if view.is_empty() => None,
                    view => Some(parsed(&DIFF_VIEWS, &one(view)?)?),
                },
            }),
            _ => return None,
        };
        params.is_empty().then_some(view)
    }

    pub fn href(&self) -> String {
        let mut query = Serializer::new(String::new());
        let landed = |query: &mut Serializer<String>, land: &Option<RevisionId>| {
            if let Some(land) = land {
                query.append_pair("land", &land.to_string());
            }
        };
        let path = match self {
            Self::Page(Route::Home { section: HomeSection::Inbox }) => return "/".to_owned(),
            Self::Page(Route::Home { section }) => {
                query.append_pair("section", named(&SECTIONS, *section));
                "/home"
            }
            Self::Page(Route::Show { change, land }) => {
                query.append_pair("id", &change.to_string());
                landed(&mut query, land);
                "/change"
            }
            Self::Page(Route::Files { view, change, land }) => {
                query.append_pair("change", &change.to_string());
                landed(&mut query, land);
                query.append_pair("view", named(&DIFF_VIEWS, *view));
                "/files"
            }
            Self::Edit { change, field } => {
                query.append_pair("change", &change.to_string()).append_pair("field", field.name());
                "/edit"
            }
            Self::Diff { change, land, view, paths } => {
                query.append_pair("change", &change.to_string());
                landed(&mut query, land);
                query.append_pair("view", named(&DIFF_VIEWS, *view));
                for path in paths {
                    query.append_pair("path", path.as_ref());
                }
                "/diff"
            }
            Self::Folder { change, land, view, folder } => {
                query.append_pair("change", &change.to_string());
                landed(&mut query, land);
                query.append_pair("view", named(&DIFF_VIEWS, *view)).append_pair("path", folder.as_ref());
                "/folder"
            }
            Self::Line { change, path, line } => {
                query
                    .append_pair("change", &change.to_string())
                    .append_pair("path", path.as_ref())
                    .append_pair("line", &line.to_string());
                "/line"
            }
            Self::Ask(Ask::Create) => return "/create".to_owned(),
            Self::Ask(Ask::CreateChild(change)) => {
                query.append_pair("of", &change.to_string());
                "/create-child"
            }
            Self::Ask(Ask::CreateParent(change)) => {
                query.append_pair("of", &change.to_string());
                "/create-parent"
            }
            Self::Ask(Ask::RemoveOwner(change)) => {
                query.append_pair("of", &change.to_string());
                "/remove-owner"
            }
            Self::Ask(Ask::RemoveParent(change)) => {
                query.append_pair("of", &change.to_string());
                "/remove-parent"
            }
            Self::Ask(Ask::Step { change, toward, view }) => {
                query.append_pair("of", &change.to_string()).append_pair("to", toward.name());
                if let Some(view) = view {
                    query.append_pair("view", named(&DIFF_VIEWS, *view));
                }
                "/step"
            }
        };
        format!("{path}?{}", query.finish())
    }

    /// The key that opens it from the pages it is linked from, as other frontends bind it.
    pub fn key(&self) -> Option<&'static str> {
        match self {
            Self::Page(Route::Files { view: DiffView::Diff, .. }) => Some("d"),
            Self::Page(Route::Files { view: DiffView::Review, .. }) => Some("r"),
            Self::Page(Route::Files { view: DiffView::Workspace, .. }) => Some("w"),
            Self::Edit { field: Field::Title, .. } => Some("!t"),
            Self::Edit { field: Field::Description, .. } => Some("!d"),
            Self::Edit { field: Field::Parent, .. } => Some("!pa"),
            Self::Ask(Ask::Create) => Some(command::CREATE_CHANGE.key),
            Self::Ask(Ask::CreateChild(_)) => Some(command::CREATE_CHILD.key),
            Self::Ask(Ask::CreateParent(_)) => Some(command::CREATE_PARENT.key),
            Self::Ask(Ask::RemoveOwner(_)) => Some(command::REMOVE_OWNER.key),
            Self::Ask(Ask::RemoveParent(_)) => Some(command::REMOVE_PARENT.key),
            Self::Ask(Ask::Step { toward: Toward::Parents, .. }) => Some(command::STEP_UP.key),
            Self::Ask(Ask::Step { toward: Toward::Children, .. }) => Some(command::STEP_DOWN.key),
            Self::Page(Route::Home { .. } | Route::Show { .. })
            | Self::Diff { .. }
            | Self::Folder { .. }
            | Self::Line { .. } => None,
        }
    }

    /// The view stepping out of this one leads to: from lines to their files, from files to
    /// their change, as from a line, from a change as it landed to as it now is, and from that to home.
    pub fn up(&self) -> Option<Self> {
        let show = |change: &ChangeId, land| Self::Page(Route::Show { change: change.clone(), land });
        match self {
            Self::Page(Route::Home { .. }) => None,
            Self::Page(Route::Show { land: None, .. }) | Self::Ask(Ask::Create) => {
                Some(Self::Page(Route::Home { section: HomeSection::Inbox }))
            }
            Self::Page(Route::Show { change, land: Some(_) })
            | Self::Edit { change, .. }
            | Self::Line { change, .. }
            | Self::Ask(
                Ask::CreateChild(change)
                | Ask::CreateParent(change)
                | Ask::RemoveOwner(change)
                | Ask::RemoveParent(change),
            ) => Some(show(change, None)),
            Self::Page(Route::Files { change, land, .. }) => Some(show(change, *land)),
            Self::Ask(Ask::Step { change, view, .. }) => Some(match view {
                Some(view) => Self::files(change.into(), *view),
                None => show(change, None),
            }),
            Self::Diff { change, land, view, .. } | Self::Folder { change, land, view, .. } => {
                Some(Self::Page(Route::Files { view: *view, change: change.clone(), land: *land }))
            }
        }
    }

    /// What the browser's tab says of it.
    pub fn title(&self, cabaret: &Cabaret) -> Result<String> {
        Ok(match self {
            Self::Page(Route::Home { .. }) => "Home".to_owned(),
            Self::Page(Route::Show { change, land: Some(_) } | Route::Files { change, land: Some(_), .. })
            | Self::Diff { change, land: Some(_), .. }
            | Self::Folder { change, land: Some(_), .. } => format!("{} as landed", cabaret.name(change)?),
            Self::Page(Route::Show { change, land: None } | Route::Files { change, land: None, .. })
            | Self::Edit { change, .. }
            | Self::Line { change, .. }
            | Self::Diff { change, land: None, .. }
            | Self::Folder { change, land: None, .. } => cabaret.name(change)?,
            Self::Ask(Ask::Create) => "Create change".to_owned(),
            Self::Ask(Ask::CreateChild(change)) => format!("Create child of {}", cabaret.called(change)?),
            Self::Ask(Ask::CreateParent(change)) => format!("Create parent of {}", cabaret.called(change)?),
            Self::Ask(Ask::RemoveOwner(change)) => format!("Remove owner of {}", cabaret.called(change)?),
            Self::Ask(Ask::Step { change, toward, .. }) => {
                let toward = match toward {
                    Toward::Parents => "Parents",
                    Toward::Children => "Children",
                };
                format!("{toward} of {}", cabaret.called(change)?)
            }
            Self::Ask(Ask::RemoveParent(change)) => format!("Remove parent of {}", cabaret.called(change)?),
        })
    }
}
