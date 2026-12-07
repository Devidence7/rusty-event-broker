use std::sync::{Arc, Mutex};

use crate::api::{EntryTransport, ExitTransport, MessageName};

#[derive(Default)]
pub struct Broker {
    exit_transports: Vec<Arc<Mutex<dyn ExitTransport>>>,
    entry_transports: Vec<Arc<Mutex<dyn EntryTransport>>>,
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
        let transport = self.exit_transports.first().ok_or_else(|| {
            format!(
                "No exit transport registered for message: {}",
                request.message_name()
            )
        })?;
        let transport = transport
            .lock()
            .map_err(|_| "Exit transport lock is poisoned".to_owned())?;
        transport.request(Arc::new(request))
    }
}
