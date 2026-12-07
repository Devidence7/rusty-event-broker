use std::collections::HashMap;
use std::sync::Arc;

use crate::api::{EntryTransport, ExitTransport, MessageName, RequestHandler};

#[derive(Default)]
pub struct InMemoryTransport {
    request_handlers: HashMap<&'static str, Arc<dyn RequestHandler>>,
}

impl InMemoryTransport {
    pub fn new() -> Self {
        Self::default()
    }
}

impl EntryTransport for InMemoryTransport {
    fn register_request_handler(&mut self, handler: Arc<dyn RequestHandler>) {
        self.request_handlers
            .insert(handler.message_name(), handler);
    }
}

impl ExitTransport for InMemoryTransport {
    fn request(&self, request: Arc<dyn MessageName>) -> Result<Arc<dyn MessageName>, String> {
        let message_name = request.message_name();
        let handler = self
            .request_handlers
            .get(message_name)
            .ok_or_else(|| format!("No transport found for message: {message_name}"))?;

        handler.handle_request(request)
    }
}
