//! LLM abstraction layer. The real implementation shells out to the macOS `fm` CLI,
//! tests inject [`mock::MockLlmClient`].

pub mod fm;
pub mod mock;

use std::time::Duration;
use thiserror::Error;

/// A single request to the language model.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LlmRequest {
    /// System-level instructions (tone, role, rules).
    pub instructions: Option<String>,
    /// The user prompt.
    pub prompt: String,
    /// Optional JSON schema (inline JSON string) for structured output.
    pub schema: Option<String>,
}

impl LlmRequest {
    pub fn new(prompt: impl Into<String>) -> Self {
        Self { prompt: prompt.into(), ..Self::default() }
    }

    pub fn with_instructions(mut self, instructions: impl Into<String>) -> Self {
        self.instructions = Some(instructions.into());
        self
    }

    pub fn with_schema(mut self, schema: impl Into<String>) -> Self {
        self.schema = Some(schema.into());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LlmError {
    #[error("LLM is unavailable: {0}")]
    Unavailable(String),
    #[error("LLM timed out after {0:?}")]
    Timeout(Duration),
    #[error("LLM command failed (status {status:?}): {stderr}")]
    Failed { status: Option<i32>, stderr: String },
    #[error("invalid LLM response: {0}")]
    InvalidResponse(String),
}

/// Abstraction over the inference engine.
pub trait LlmClient: Send + Sync {
    fn respond(&self, request: &LlmRequest) -> Result<String, LlmError>;
}
