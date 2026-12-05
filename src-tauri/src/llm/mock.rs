//! Test double for [`LlmClient`].

use super::{LlmClient, LlmError, LlmRequest};
use std::collections::VecDeque;
use std::sync::Mutex;

/// Returns queued responses in order and records every request it receives.
/// When the queue is empty it returns `LlmError::Unavailable`.
#[derive(Debug, Default)]
pub struct MockLlmClient {
    responses: Mutex<VecDeque<Result<String, LlmError>>>,
    requests: Mutex<Vec<LlmRequest>>,
}

impl MockLlmClient {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_responses<I, S>(responses: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let queue = responses.into_iter().map(|r| Ok(r.into())).collect();
        Self { responses: Mutex::new(queue), requests: Mutex::default() }
    }

    pub fn push_response(&self, response: impl Into<String>) {
        self.lock_responses().push_back(Ok(response.into()));
    }

    pub fn push_error(&self, error: LlmError) {
        self.lock_responses().push_back(Err(error));
    }

    pub fn requests(&self) -> Vec<LlmRequest> {
        self.requests.lock().expect("mock poisoned").clone()
    }

    fn lock_responses(&self) -> std::sync::MutexGuard<'_, VecDeque<Result<String, LlmError>>> {
        self.responses.lock().expect("mock poisoned")
    }
}

impl LlmClient for MockLlmClient {
    fn respond(&self, request: &LlmRequest) -> Result<String, LlmError> {
        self.requests.lock().expect("mock poisoned").push(request.clone());
        self.lock_responses()
            .pop_front()
            .unwrap_or_else(|| Err(LlmError::Unavailable("mock has no queued response".into())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_queued_responses_in_order() {
        let mock = MockLlmClient::with_responses(["first", "second"]);
        let req = LlmRequest::new("hi");
        assert_eq!(mock.respond(&req).unwrap(), "first");
        assert_eq!(mock.respond(&req).unwrap(), "second");
    }

    #[test]
    fn empty_queue_is_unavailable() {
        let mock = MockLlmClient::new();
        let err = mock.respond(&LlmRequest::new("hi")).unwrap_err();
        assert!(matches!(err, LlmError::Unavailable(_)));
    }

    #[test]
    fn can_queue_errors() {
        let mock = MockLlmClient::new();
        mock.push_error(LlmError::InvalidResponse("bad".into()));
        mock.push_response("ok");
        assert_eq!(
            mock.respond(&LlmRequest::new("a")),
            Err(LlmError::InvalidResponse("bad".into()))
        );
        assert_eq!(mock.respond(&LlmRequest::new("b")).unwrap(), "ok");
    }

    #[test]
    fn records_requests() {
        let mock = MockLlmClient::with_responses(["x"]);
        let req = LlmRequest::new("prompt")
            .with_instructions("inst")
            .with_schema("{}");
        mock.respond(&req).unwrap();
        assert_eq!(mock.requests(), vec![req]);
    }
}
