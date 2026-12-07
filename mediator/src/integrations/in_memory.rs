use std::collections::HashMap;
use std::sync::Arc;

use crate::api::{
    AsyncEntryTransport, AsyncExitTransport, AsyncRequestHandler, EntryTransport, ExitTransport,
    MessageName, RequestFuture, RequestHandler,
};

#[derive(Default)]
pub struct InMemoryTransport {
    request_handlers: HashMap<&'static str, Arc<dyn RequestHandler>>,
    async_request_handlers: HashMap<&'static str, Arc<dyn AsyncRequestHandler>>,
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

impl AsyncEntryTransport for InMemoryTransport {
    fn register_async_request_handler(&mut self, handler: Arc<dyn AsyncRequestHandler>) {
        self.async_request_handlers
            .insert(handler.message_name(), handler);
    }
}

impl AsyncExitTransport for InMemoryTransport {
    fn request_async(&self, request: Arc<dyn MessageName>) -> RequestFuture<'_> {
        Box::pin(async move {
            let message_name = request.message_name();
            let handler = self
                .async_request_handlers
                .get(message_name)
                .ok_or_else(|| format!("No async handler found for message: {message_name}"))?;
            handler.handle_request_async(request).await
        })
    }
}
