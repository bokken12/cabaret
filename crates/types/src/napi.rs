//! How the value types cross into JS: each as its string form.

// The napi boundary requires owned values for JS primitives.
#![allow(clippy::needless_pass_by_value)]

use std::collections::BTreeSet;

use napi::{
    bindgen_prelude::{FromNapiValue, ToNapiValue},
    sys,
};
use nonempty_collections::NEBTreeSet;

use crate::{
    change_id::ChangeId,
    error::Error,
    repo_path::{RepoPath, RepoPaths},
    revision::RevisionId,
    workspace_id::WorkspaceId,
};

// TODO(joel): rid myself of unsafe
macro_rules! to_string {
    ($($t:ty),*) => {$(
        impl ToNapiValue for $t {
            unsafe fn to_napi_value(env: sys::napi_env, val: Self) -> napi::Result<sys::napi_value> {
                unsafe { String::to_napi_value(env, val.to_string()) }
            }
        }
    )*};
}

macro_rules! from_str {
    ($($t:ty),*) => {$(
        impl FromNapiValue for $t {
            unsafe fn from_napi_value(env: sys::napi_env, val: sys::napi_value) -> napi::Result<Self> {
                Ok(unsafe { String::from_napi_value(env, val)? }.parse().map_err(Error::from)?)
            }
        }
    )*};
}

to_string!(ChangeId, RepoPath, RevisionId, WorkspaceId);
from_str!(ChangeId, RepoPath, RevisionId);

impl FromNapiValue for RepoPaths {
    unsafe fn from_napi_value(env: sys::napi_env, val: sys::napi_value) -> napi::Result<Self> {
        let paths = unsafe { BTreeSet::from_napi_value(env, val)? };
        let paths = NEBTreeSet::try_from_set(paths).ok_or_else(|| napi::Error::from_reason("no files are given"))?;
        Ok(Self(paths))
    }
}
