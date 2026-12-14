//! Scale guards: tests that keep costs which grow with vault age visible and owned.
//!
//! [`hot_queries`] runs named backend actions on the `tiny` seeded vault with the statement
//! trace on and checks the plan of every statement against a registry of known full scans of
//! growing tables. [`growth_registry`] requires every device-local table to be registered with
//! the bound that keeps it from growing, or with the scale step that adds one.
//!
//! Both registries hold today's known costs, so the tests pass on the current code and fail on a
//! new cost or on an entry that no longer matches. A scale step that removes a cost removes its
//! entry in the same change.
//!
//! [`action_contracts`] reports what each common user action costs on a seeded vault. It fails on
//! no cost; its reports are compared between profiles and between commits.

mod action_contracts;
mod actions;
mod growth_registry;
mod hot_queries;
mod idle_ledger;
