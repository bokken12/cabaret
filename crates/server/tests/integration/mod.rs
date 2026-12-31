// TODO-someday(joel): share the fixture as a crate rather than by path, which runs its own test
// here again and leaves what these tests do not use dead.
#[allow(dead_code)]
#[path = "../../../lib/tests/integration/fixture.rs"]
mod fixture;

mod auth;
mod calls;
mod exports;
mod latest;
mod site;
mod sync;
