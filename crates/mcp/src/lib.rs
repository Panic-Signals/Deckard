//! A Model Context Protocol (MCP) server over local HTTP, for an AI client to work the
//! app (docs/superpowers/specs/2026-12-01-mcp-server-design.md). This crate knows the
//! protocol and nothing of DECKARD's projects: the app supplies the tools and runs them.

mod http;
#[cfg(test)]
mod http_tests;
mod protocol;
#[cfg(test)]
mod protocol_tests;

pub use http::{MAX_BODY, NOT_IN_TIME, Request, Server};
pub use protocol::{Headers, Info, Reply, ToolDef, handle};
