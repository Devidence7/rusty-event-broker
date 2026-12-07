use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use super::MessageName;

pub trait RequestHandler: MessageName {
    fn handle_request(&self, request: Arc<dyn MessageName>)
    -> Result<Arc<dyn MessageName>, String>;
}

pub type RequestFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Arc<dyn MessageName>, String>> + Send + 'a>>;

pub trait AsyncRequestHandler: MessageName {
    fn handle_request_async(&self, request: Arc<dyn MessageName>) -> RequestFuture<'_>;
}

pub trait MessageHandler: MessageName {
    fn handle_message(&self, message: Arc<dyn MessageName>) -> Result<(), String>;
}

pub type DeliveryFuture<'a> = Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;

pub trait AsyncMessageHandler: MessageName {
    fn handle_message_async(&self, message: Arc<dyn MessageName>) -> DeliveryFuture<'_>;
}
