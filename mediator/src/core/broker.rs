use std::future::Future;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_timer::Delay;
use futures_util::future::{Either, select};

use crate::api::{AsyncExitTransport, EntryTransport, ExitTransport, MessageName};

enum Delivery {
    Send,
    Publish,
}

#[derive(Default)]
pub struct Broker {
    exit_transports: Vec<Arc<Mutex<dyn ExitTransport>>>,
    entry_transports: Vec<Arc<Mutex<dyn EntryTransport>>>,
    async_exit_transports: Vec<Arc<dyn AsyncExitTransport>>,
}

impl Broker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_exit_transport(&mut self, transport: Arc<Mutex<dyn ExitTransport>>) {
        self.exit_transports.push(transport);
    }

    pub fn register_entry_transport(&mut self, transport: Arc<Mutex<dyn EntryTransport>>) {
        self.entry_transports.push(transport);
    }

    pub fn register_async_exit_transport(&mut self, transport: Arc<dyn AsyncExitTransport>) {
        self.async_exit_transports.push(transport);
    }

    #[allow(
        clippy::extra_unused_lifetimes,
        reason = "Preserve the lifetime parameter accepted by existing callers"
    )]
    pub fn handle_request<'a, TRequest, TResponse>(
        &self,
        request: TRequest,
    ) -> Result<Arc<dyn MessageName>, String>
    where
        TRequest: MessageName + 'static,
        TResponse: MessageName + 'static,
    {
        self.with_exit_transport(request, |transport, request| transport.request(request))
    }

    pub fn request<TRequest, TResponse>(&self, request: TRequest) -> Result<Arc<TResponse>, String>
    where
        TRequest: MessageName,
        TResponse: MessageName,
    {
        downcast_response(self.handle_request::<TRequest, TResponse>(request)?)
    }

    pub fn send(&self, message: impl MessageName) -> Result<(), String> {
        self.with_exit_transport(message, |transport, message| transport.send(message))
    }

    pub fn publish(&self, message: impl MessageName) -> Result<(), String> {
        self.with_exit_transport(message, |transport, message| transport.publish(message))
    }

    fn with_exit_transport<T>(
        &self,
        message: impl MessageName,
        operation: impl FnOnce(&dyn ExitTransport, Arc<dyn MessageName>) -> Result<T, String>,
    ) -> Result<T, String> {
        let transport = self.exit_transports.first().ok_or_else(|| {
            format!(
                "No exit transport registered for message: {}",
                message.message_name()
            )
        })?;
        let transport = transport
            .lock()
            .map_err(|_| "Exit transport lock is poisoned".to_owned())?;
        operation(&*transport, Arc::new(message))
    }

    pub fn handle_request_async<TRequest, TResponse>(
        &self,
        request: TRequest,
    ) -> impl Future<Output = Result<Arc<TResponse>, String>> + Send + 'static + use<TRequest, TResponse>
    where
        TRequest: MessageName,
        TResponse: MessageName,
    {
        let transport = self.async_exit_transports.first().cloned();
        async move {
            let transport = require_async_transport(transport, &request)?;
            downcast_response(transport.request_async(Arc::new(request)).await?)
        }
    }

    pub fn handle_request_async_with_timeout<TRequest, TResponse>(
        &self,
        request: TRequest,
        timeout: Duration,
    ) -> impl Future<Output = Result<Arc<TResponse>, String>> + Send + 'static + use<TRequest, TResponse>
    where
        TRequest: MessageName,
        TResponse: MessageName,
    {
        let request = self.handle_request_async(request);
        async move {
            if !timeout.is_zero() {
                let timer = pin!(Delay::new(timeout));
                let request = pin!(request);
                if let Either::Right((response, _)) = select(timer, request).await {
                    return response;
                }
            }
            Err(format!("Request timed out after {timeout:?}"))
        }
    }

    pub fn send_async<TMessage: MessageName>(
        &self,
        message: TMessage,
    ) -> impl Future<Output = Result<(), String>> + Send + 'static + use<TMessage> {
        self.deliver_async(message, Delivery::Send)
    }

    pub fn publish_async<TMessage: MessageName>(
        &self,
        message: TMessage,
    ) -> impl Future<Output = Result<(), String>> + Send + 'static + use<TMessage> {
        self.deliver_async(message, Delivery::Publish)
    }

    fn deliver_async<TMessage: MessageName>(
        &self,
        message: TMessage,
        delivery: Delivery,
    ) -> impl Future<Output = Result<(), String>> + Send + 'static + use<TMessage> {
        let transport = self.async_exit_transports.first().cloned();
        async move {
            let transport = require_async_transport(transport, &message)?;
            let message = Arc::new(message);
            match delivery {
                Delivery::Send => transport.send_async(message),
                Delivery::Publish => transport.publish_async(message),
            }
            .await
        }
    }
}

fn require_async_transport(
    transport: Option<Arc<dyn AsyncExitTransport>>,
    message: &dyn MessageName,
) -> Result<Arc<dyn AsyncExitTransport>, String> {
    transport.ok_or_else(|| {
        format!(
            "No async exit transport registered for message: {}",
            message.message_name()
        )
    })
}

fn downcast_response<TResponse: MessageName>(
    response: Arc<dyn MessageName>,
) -> Result<Arc<TResponse>, String> {
    let message_name = response.message_name();
    response
        .downcast_arc::<TResponse>()
        .ok_or_else(|| format!("Response message `{message_name}` has an unexpected Rust type"))
}
