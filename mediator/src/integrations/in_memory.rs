use std::collections::HashMap;
use std::sync::Arc;

use futures_util::future::join_all;

use crate::api::{
    AsyncEntryTransport, AsyncExitTransport, AsyncMessageHandler, AsyncRequestHandler,
    DeliveryFuture, EntryTransport, ExitTransport, MessageHandler, MessageName, RequestFuture,
    RequestHandler,
};

#[derive(Default)]
pub struct InMemoryTransport {
    request_handlers: HashMap<&'static str, Arc<dyn RequestHandler>>,
    async_request_handlers: HashMap<&'static str, Arc<dyn AsyncRequestHandler>>,
    message_handlers: HashMap<&'static str, Arc<dyn MessageHandler>>,
    async_message_handlers: HashMap<&'static str, Arc<dyn AsyncMessageHandler>>,
    subscribers: HashMap<&'static str, Vec<Arc<dyn MessageHandler>>>,
    async_subscribers: HashMap<&'static str, Vec<Arc<dyn AsyncMessageHandler>>>,
}

impl InMemoryTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_message_handler(&mut self, handler: Arc<dyn MessageHandler>) {
        self.message_handlers
            .insert(handler.message_name(), handler);
    }

    pub fn register_async_message_handler(&mut self, handler: Arc<dyn AsyncMessageHandler>) {
        self.async_message_handlers
            .insert(handler.message_name(), handler);
    }

    pub fn subscribe(&mut self, handler: Arc<dyn MessageHandler>) {
        self.subscribers
            .entry(handler.message_name())
            .or_default()
            .push(handler);
    }

    pub fn subscribe_async(&mut self, handler: Arc<dyn AsyncMessageHandler>) {
        self.async_subscribers
            .entry(handler.message_name())
            .or_default()
            .push(handler);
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

    fn send(&self, message: Arc<dyn MessageName>) -> Result<(), String> {
        let name = message.message_name();
        let handler = self
            .message_handlers
            .get(name)
            .ok_or_else(|| format!("No send handler found for message: {name}"))?;
        handler.handle_message(message)
    }

    fn publish(&self, message: Arc<dyn MessageName>) -> Result<(), String> {
        self.subscribers
            .get(message.message_name())
            .into_iter()
            .flatten()
            .map(|subscriber| subscriber.handle_message(message.clone()))
            .fold(Ok(()), Result::and)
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

    fn send_async(&self, message: Arc<dyn MessageName>) -> DeliveryFuture<'_> {
        Box::pin(async move {
            let name = message.message_name();
            let handler = self
                .async_message_handlers
                .get(name)
                .ok_or_else(|| format!("No async send handler found for message: {name}"))?;
            handler.handle_message_async(message).await
        })
    }

    fn publish_async(&self, message: Arc<dyn MessageName>) -> DeliveryFuture<'_> {
        Box::pin(async move {
            let deliveries = self
                .async_subscribers
                .get(message.message_name())
                .into_iter()
                .flatten()
                .map(|subscriber| subscriber.handle_message_async(message.clone()));
            join_all(deliveries).await.into_iter().collect()
        })
    }
}
