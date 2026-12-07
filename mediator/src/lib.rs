extern crate self as mediator;

mod api;
mod core;
pub mod integrations;

pub use api::{
    AsyncEntryTransport, AsyncExitTransport, AsyncRequestHandler, EntryTransport, ExitTransport,
    MessageName, RequestFuture, RequestHandler,
};
pub use core::Broker;
#[doc(hidden)]
pub use core::{__handle_typed_request, __handle_typed_request_async};
pub use integrations::InMemoryTransport;
pub use mediator_macros::{message, request_handler};
