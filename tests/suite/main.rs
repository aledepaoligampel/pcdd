//! The program tested from outside, as a process. On Windows the build workflow tries it instead.
#![cfg(unix)]
mod budget;
mod checks;
mod experience;
mod install;
mod latency;
mod models;
mod npm;
mod reviews;
mod site;
mod specs;
mod stats;
mod status;
mod support;
