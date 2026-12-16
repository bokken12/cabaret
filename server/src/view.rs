//! What the web UI shows, and the URL of each: a URL is parsed into a [`View`] and a view links
//! by its [`View::href`], so the two cannot drift apart.

use cabaret_lib::{ChangeId, ChangedFile, DiffView, HomeSection, RepoPath, RevisionId, Route, Target};
use form_urlencoded::Serializer;

const SECTIONS: [(HomeSection, &str); 3] =
    [(HomeSection::Review, "review"), (HomeSection::Owned, "owned"), (HomeSection::Workspaces, "workspaces")];

const DIFF_VIEWS: [(DiffView, &str); 3] =
    [(DiffView::Diff, "diff"), (DiffView::Review, "review"), (DiffView::Workspace, "workspace")];

fn named<T: Copy + PartialEq>(names: &[(T, &'static str)], value: T) -> &'static str {
    names.iter().find(|(named, _)| *named == value).expect("every value is named").1
}

fn parsed<T: Copy>(names: &[(T, &'static str)], name: &str) -> Option<T> {
    names.iter().find(|(_, named)| *named == name).map(|(value, _)| *value)
}

/// Text of a change that its page opens to edit where it shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Title,
    Description,
}

const FIELDS: [(Field, &str); 2] = [(Field::Title, "title"), (Field::Description, "description")];

impl Field {
    /// The field `target` shows, and of which change.
    pub fn of(target: &Target) -> Option<(&ChangeId, Self)> {
        match target {
            Target::Title { change } => Some((change, Self::Title)),
            Target::Description { change } => Some((change, Self::Description)),
            _ => None,
        }
    }

    /// As forms and URLs name it.
    pub fn name(self) -> &'static str { named(&FIELDS, self) }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    Page(Route),
    /// `change`'s page with `field` open to edit where it stands.
    Edit {
        change: ChangeId,
        field: Field,
    },
    /// The diffs of `paths` among the files `change`'s `view` diffs, all of them when empty.
    Diff {
        change: ChangeId,
        view: DiffView,
        paths: Vec<RepoPath>,
    },
    /// The diffs of `paths` among the files the land of `change` that `commit` made brought, all
    /// of them when empty.
    LandDiff {
        change: ChangeId,
        commit: RevisionId,
        paths: Vec<RepoPath>,
    },
}

impl View {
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
        let view = match path {
            "/" => Self::Page(Route::Home { section: HomeSection::Review }),
            "/home" => Self::Page(Route::Home { section: parsed(&SECTIONS, &one(take("section"))?)? }),
            "/change" => Self::Page(Route::Show { change: one(take("id"))?.parse().ok()? }),
            "/files" => Self::Page(Route::Files {
                change: one(take("change"))?.parse().ok()?,
                view: parsed(&DIFF_VIEWS, &one(take("view"))?)?,
            }),
            "/edit" => {
                Self::Edit { change: one(take("change"))?.parse().ok()?, field: parsed(&FIELDS, &one(take("field"))?)? }
            }
            "/diff" => Self::Diff {
                change: one(take("change"))?.parse().ok()?,
                view: parsed(&DIFF_VIEWS, &one(take("view"))?)?,
                paths: take("path").iter().map(|path| path.parse().ok()).collect::<Option<_>>()?,
            },
            "/land" => Self::Page(Route::Land {
                change: one(take("change"))?.parse().ok()?,
                commit: one(take("commit"))?.parse().ok()?,
            }),
            "/land/files" => Self::Page(Route::LandFiles {
                change: one(take("change"))?.parse().ok()?,
                commit: one(take("commit"))?.parse().ok()?,
            }),
            "/land/diff" => Self::LandDiff {
                change: one(take("change"))?.parse().ok()?,
                commit: one(take("commit"))?.parse().ok()?,
                paths: take("path").iter().map(|path| path.parse().ok()).collect::<Option<_>>()?,
            },
            _ => return None,
        };
        params.is_empty().then_some(view)
    }

    pub fn href(&self) -> String {
        let mut query = Serializer::new(String::new());
        let path = match self {
            Self::Page(Route::Home { section: HomeSection::Review }) => return "/".to_owned(),
            Self::Page(Route::Home { section }) => {
                query.append_pair("section", named(&SECTIONS, *section));
                "/home"
            }
            Self::Page(Route::Show { change }) => {
                query.append_pair("id", &change.to_string());
                "/change"
            }
            Self::Page(Route::Files { view, change }) => {
                query.append_pair("change", &change.to_string()).append_pair("view", named(&DIFF_VIEWS, *view));
                "/files"
            }
            Self::Edit { change, field } => {
                query.append_pair("change", &change.to_string()).append_pair("field", field.name());
                "/edit"
            }
            Self::Diff { change, view, paths } => {
                query.append_pair("change", &change.to_string()).append_pair("view", named(&DIFF_VIEWS, *view));
                for path in paths {
                    query.append_pair("path", path.as_ref());
                }
                "/diff"
            }
            Self::Page(Route::Land { change, commit }) => {
                query.append_pair("change", &change.to_string()).append_pair("commit", &commit.to_string());
                "/land"
            }
            Self::Page(Route::LandFiles { change, commit }) => {
                query.append_pair("change", &change.to_string()).append_pair("commit", &commit.to_string());
                "/land/files"
            }
            Self::LandDiff { change, commit, paths } => {
                query.append_pair("change", &change.to_string()).append_pair("commit", &commit.to_string());
                for path in paths {
                    query.append_pair("path", path.as_ref());
                }
                "/land/diff"
            }
        };
        format!("{path}?{}", query.finish())
    }

    /// The view `target` leads to; `None` for one that leads nowhere on the web.
    pub fn of(target: &Target) -> Option<Self> {
        Some(match target {
            Target::Change { change, .. } => Self::Page(Route::Show { change: change.clone() }),
            Target::Home { section } => Self::Page(Route::Home { section: *section }),
            Target::Files { view, change } => Self::Page(Route::Files { view: *view, change: change.clone() }),
            Target::Diff { view, change, files } => Self::Diff {
                change: change.clone(),
                view: *view,
                // Both ends of a rename, which is only seen as one with its source in view.
                paths: files.iter().flat_map(ChangedFile::paths).cloned().collect(),
            },
            Target::Land { change, commit } => Self::Page(Route::Land { change: change.clone(), commit: *commit }),
            Target::LandFiles { change, commit } => {
                Self::Page(Route::LandFiles { change: change.clone(), commit: *commit })
            }
            Target::LandDiff { change, commit, files } => Self::LandDiff {
                change: change.clone(),
                commit: *commit,
                paths: files.iter().flat_map(ChangedFile::paths).cloned().collect(),
            },
            // Changed where they are shown, by controls of their own.
            Target::Title { .. }
            | Target::Description { .. }
            | Target::Owners { .. }
            | Target::Bases { .. }
            | Target::Endorsers { .. }
            | Target::Status { .. }
            | Target::Reviewing { .. }
            | Target::Parents { .. } => return None,
        })
    }

    /// The key that opens it from the pages it is linked from, as other frontends bind it.
    pub fn key(&self) -> Option<&'static str> {
        match self {
            Self::Page(Route::Files { view: DiffView::Diff, .. } | Route::LandFiles { .. }) => Some("d"),
            Self::Page(Route::Files { view: DiffView::Review, .. }) => Some("r"),
            Self::Page(Route::Files { view: DiffView::Workspace, .. }) => Some("w"),
            Self::Edit { field: Field::Title, .. } => Some("!t"),
            Self::Edit { field: Field::Description, .. } => Some("!d"),
            Self::Page(Route::Home { .. } | Route::Show { .. } | Route::Land { .. })
            | Self::Diff { .. }
            | Self::LandDiff { .. } => None,
        }
    }

    /// The view stepping out of this one leads to: from lines to their files, from files to
    /// their change, from a land to the change as it now is, and from a change to home.
    pub fn up(&self) -> Option<Self> {
        match self {
            Self::Page(Route::Home { .. }) => None,
            Self::Page(Route::Show { .. }) => Some(Self::Page(Route::Home { section: HomeSection::Review })),
            Self::Page(Route::Files { change, .. }) | Self::Edit { change, .. } => {
                Some(Self::Page(Route::Show { change: change.clone() }))
            }
            Self::Diff { change, view, .. } => Some(Self::Page(Route::Files { view: *view, change: change.clone() })),
            Self::Page(Route::Land { change, .. }) => Some(Self::Page(Route::Show { change: change.clone() })),
            Self::Page(Route::LandFiles { change, commit }) => {
                Some(Self::Page(Route::Land { change: change.clone(), commit: *commit }))
            }
            Self::LandDiff { change, commit, .. } => {
                Some(Self::Page(Route::LandFiles { change: change.clone(), commit: *commit }))
            }
        }
    }

    /// What the browser's tab says of it.
    pub fn title(&self) -> String {
        match self {
            Self::Page(Route::Home { .. }) => "Home".to_owned(),
            Self::Page(Route::Show { change } | Route::Files { change, .. })
            | Self::Edit { change, .. }
            | Self::Diff { change, .. } => change.to_string(),
            Self::Page(Route::Land { change, .. } | Route::LandFiles { change, .. })
            | Self::LandDiff { change, .. } => format!("{change} as landed"),
        }
    }
}
