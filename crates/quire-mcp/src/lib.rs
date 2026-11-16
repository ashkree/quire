//! Quire MCP library: stdio Model Context Protocol server over `quire-core`.

use quire_core::sqlx::SqlitePool;
use rmcp::handler::server::ServerHandler;
use rmcp::model::CallToolResult;
use rmcp::service::serve_server;
use rmcp::transport::io::stdio;
use rmcp::{tool_handler, tool_router};

pub const SERVER_INSTRUCTIONS: &str =
    "The vault is the only source of facts; bullets cannot be rewritten; summaries and emails must not introduce numbers absent from the vault.";

#[derive(Clone)]
pub struct QuireMcpServer {
    pool: SqlitePool,
}

impl QuireMcpServer {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }
}

#[tool_router(allow_empty)]
impl QuireMcpServer {}

#[tool_handler(
    name = "quire",
    instructions = "The vault is the only source of facts; bullets cannot be rewritten; summaries and emails must not introduce numbers absent from the vault."
)]
impl ServerHandler for QuireMcpServer {}

/// Run the Quire MCP server over stdio.
pub async fn run_stdio_server(pool: SqlitePool) -> anyhow::Result<()> {
    let server = QuireMcpServer::new(pool);
    let service = serve_server(server, stdio()).await?;
    service.waiting().await?;
    Ok(())
}

/// Helper to create a standardized tool error result per MCP-3.
/// Returns `isError: true` and structured JSON `{ "code", "message", "details" }`.
pub fn tool_error(
    code: impl Into<String>,
    message: impl Into<String>,
    details: serde_json::Value,
) -> CallToolResult {
    let payload = serde_json::json!({
        "code": code.into(),
        "message": message.into(),
        "details": details,
    });
    CallToolResult::structured_error(payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_server_info_and_instructions() {
        let pool = SqlitePool::connect_lazy("sqlite::memory:").unwrap();
        let server = QuireMcpServer::new(pool);
        let info = server.get_info();
        assert_eq!(info.server_info.name, "quire");
        assert_eq!(info.server_info.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.instructions.as_deref(), Some(SERVER_INSTRUCTIONS));
    }

    #[test]
    fn test_tool_error_format() {
        let err = tool_error(
            "UNKNOWN_ID",
            "Item not found",
            serde_json::json!({ "id": "123" }),
        );
        assert_eq!(err.is_error, Some(true));
        let structured = err.structured_content.expect("structured content");
        assert_eq!(structured["code"], "UNKNOWN_ID");
        assert_eq!(structured["message"], "Item not found");
        assert_eq!(structured["details"]["id"], "123");
    }
}
