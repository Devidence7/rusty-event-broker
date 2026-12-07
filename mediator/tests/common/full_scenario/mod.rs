use std::sync::{Arc, Mutex};

use mediator::{Broker, EntryTransport, InMemoryTransport};

use self::handlers::{A1RequestHandler, A2RequestHandler, B1RequestHandler};

pub mod handlers;
pub mod requests;

pub fn setup() -> Broker {
    let mut broker = Broker::new();

    let mut transport = InMemoryTransport::new();
    transport.register_request_handler(Arc::new(A1RequestHandler {}));
    transport.register_request_handler(Arc::new(A2RequestHandler {}));
    transport.register_request_handler(Arc::new(B1RequestHandler {}));

    let transport = Arc::new(Mutex::new(transport));
    broker.register_exit_transport(transport.clone());
    broker.register_entry_transport(transport);

    broker
}
