use std::sync::Arc;

use super::{AsyncRequestHandler, MessageName, RequestFuture, RequestHandler};

pub trait ExitTransport {
    fn request(&self, request: Arc<dyn MessageName>) -> Result<Arc<dyn MessageName>, String>;
}

pub trait EntryTransport {
    fn register_request_handler(&mut self, handler: Arc<dyn RequestHandler>);
}

pub trait AsyncExitTransport: Send + Sync {
    fn request_async(&self, request: Arc<dyn MessageName>) -> RequestFuture<'_>;
}

pub trait AsyncEntryTransport {
    fn register_async_request_handler(&mut self, handler: Arc<dyn AsyncRequestHandler>);
}
