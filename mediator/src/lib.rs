extern crate self as mediator;

mod api;
mod core;
pub mod integrations;

pub use api::{EntryTransport, ExitTransport, MessageName, RequestHandler};
#[doc(hidden)]
pub use core::__handle_typed_request;
pub use core::Broker;
pub use integrations::InMemoryTransport;
pub use mediator_macros::{message, request_handler};
