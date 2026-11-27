//! Workspace-level integration-test harness.
//!
//! This crate intentionally contains no runtime code. The real shared library
//! is `pixel-alarm-core`; the integration tests in `tests/` live here so that
//! `cargo test --workspace` discovers them at the workspace root.
