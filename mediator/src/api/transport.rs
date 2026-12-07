use std::sync::Arc;

use super::{AsyncRequestHandler, DeliveryFuture, MessageName, RequestFuture, RequestHandler};

pub trait ExitTransport {
    fn request(&self, request: Arc<dyn MessageName>) -> Result<Arc<dyn MessageName>, String>;

    fn send(&self, _message: Arc<dyn MessageName>) -> Result<(), String> {
        Err("Transport does not support send".to_owned())
    }

    fn publish(&self, _message: Arc<dyn MessageName>) -> Result<(), String> {
        Err("Transport does not support publish".to_owned())
    }
}

pub trait EntryTransport {
    fn register_request_handler(&mut self, handler: Arc<dyn RequestHandler>);
}

pub trait AsyncExitTransport: Send + Sync {
    fn request_async(&self, request: Arc<dyn MessageName>) -> RequestFuture<'_>;

    fn send_async(&self, _message: Arc<dyn MessageName>) -> DeliveryFuture<'_> {
        Box::pin(async { Err("Transport does not support async send".to_owned()) })
    }

    fn publish_async(&self, _message: Arc<dyn MessageName>) -> DeliveryFuture<'_> {
        Box::pin(async { Err("Transport does not support async publish".to_owned()) })
    }
}

pub trait AsyncEntryTransport {
    fn register_async_request_handler(&mut self, handler: Arc<dyn AsyncRequestHandler>);
}
