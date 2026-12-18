//! The two stdio MCP servers (C# Core/DelegationMcp.cs, Core/AgentIO/AgentIOMcp.cs): one JSON-RPC loop, two tool sets. Owner: W7-C.

pub mod delegation;
pub mod events;
pub mod serve;
pub mod terminal;
pub mod workspace;
