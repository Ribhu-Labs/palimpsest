//! The acceptance test of `VISION.md` for the editors. This file is the owner's too once it is on
//! `main`, and the helpers are not: each may have a part that no test here uses.

#[allow(dead_code)]
#[path = "../support/browser.rs"]
mod browser;
#[allow(dead_code)]
#[path = "../support/directory.rs"]
mod directory;
#[allow(dead_code)]
#[path = "../support/editors.rs"]
mod editors;

mod a14_editors;
