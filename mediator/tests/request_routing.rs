use std::any::Any;
use std::future::{Future, poll_fn};
use std::panic;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use mediator::integrations::InMemoryTransport;
use mediator::{
    AsyncEntryTransport, Broker, EntryTransport, MessageName, RequestHandler, message,
    request_handler,
};

#[message("GreetingRequest")]
struct GreetingRequest {
    name: String,
}

#[message("Reply")]
struct Reply(String);

#[request_handler(GreetingHandler, "GreetingRequest", "Reply")]
fn handle_request(&self, request: Arc<GreetingRequest>) -> Result<Arc<Reply>, String> {
    if request.name.is_empty() {
        return Err("Name is required".to_owned());
    }
    Ok(Arc::new(Reply(format!("Hello, {}", request.name))))
}

#[mediator_macros::message(StatusRequest)]
struct StatusRequest;

#[message(StatusRequest)]
struct StatusHandler;

impl RequestHandler for StatusHandler {
    fn handle_request(
        &self,
        request: Arc<dyn MessageName>,
    ) -> Result<Arc<dyn MessageName>, String> {
        request
            .as_any()
            .downcast_ref::<StatusRequest>()
            .ok_or("Expected a status request")?;
        Ok(Arc::new(Reply("Ready".to_owned())))
    }
}

fn broker_with_transport(transport: Arc<Mutex<InMemoryTransport>>) -> Broker {
    let mut broker = Broker::new();
    broker.register_exit_transport(transport.clone());
    broker.register_entry_transport(transport);
    broker
}

#[test]
fn routes_requests_to_registered_handlers_by_message_name() {
    #[message("UnregisteredRequest")]
    struct UnregisteredRequest;

    let mut transport = InMemoryTransport::new();
    transport.register_request_handler(Arc::new(GreetingHandler {}));
    transport.register_request_handler(Arc::new(StatusHandler));
    let broker = broker_with_transport(Arc::new(Mutex::new(transport)));

    let greeting = broker
        .handle_request::<GreetingRequest, Reply>(GreetingRequest {
            name: "Sam".to_owned(),
        })
        .expect("the request should reach the greeting handler");
    assert_eq!(greeting.message_name(), "Reply");

    let status = broker
        .handle_request::<StatusRequest, Reply>(StatusRequest)
        .expect("the request should reach the status handler");
    for (response, expected) in [(greeting, "Hello, Sam"), (status, "Ready")] {
        let reply = response
            .as_any()
            .downcast_ref::<Reply>()
            .expect("the response should preserve its concrete type");
        assert_eq!(reply.0, expected);
    }

    let missing = broker.handle_request::<UnregisteredRequest, Reply>(UnregisteredRequest);
    assert_eq!(
        missing.err().as_deref(),
        Some("No transport found for message: UnregisteredRequest")
    );
}

#[test]
fn async_requests_can_overlap_through_the_same_transport() {
    #[request_handler(AsyncGreetingHandler, "GreetingRequest", "Reply")]
    async fn handle_request(&self, request: Arc<GreetingRequest>) -> Result<Arc<Reply>, String> {
        let mut yielded = false;
        poll_fn(|context| {
            if yielded {
                Poll::Ready(())
            } else {
                yielded = true;
                context.waker().wake_by_ref();
                Poll::Pending
            }
        })
        .await;
        GreetingHandler {}.handle_request(request)
    }

    let mut transport = InMemoryTransport::new();
    transport.register_async_request_handler(Arc::new(AsyncGreetingHandler {}));
    let mut broker = Broker::new();
    broker.register_async_exit_transport(Arc::new(transport));

    let mut greeting = pin!(broker.handle_request_async::<_, Reply>(GreetingRequest {
        name: "Sam".to_owned(),
    }));
    let mut empty_name = pin!(broker.handle_request_async::<_, Reply>(GreetingRequest {
        name: String::new(),
    }));
    drop(broker);

    let mut context = Context::from_waker(Waker::noop());
    assert!(greeting.as_mut().poll(&mut context).is_pending());
    assert!(empty_name.as_mut().poll(&mut context).is_pending());

    let Poll::Ready(Ok(reply)) = greeting.poll(&mut context) else {
        panic!("the greeting should complete with its typed response");
    };
    assert_eq!(reply.0, "Hello, Sam");

    let Poll::Ready(Err(error)) = empty_name.poll(&mut context) else {
        panic!("the invalid greeting should complete with its handler error");
    };
    assert_eq!(error, "Name is required");
}

#[test]
fn typed_handler_rejects_a_name_collision_and_preserves_handler_errors() {
    struct OtherRequest;

    impl MessageName for OtherRequest {
        fn message_name(&self) -> &'static str {
            "GreetingRequest"
        }

        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    let mut transport = InMemoryTransport::new();
    transport.register_request_handler(Arc::new(GreetingHandler {}));
    let broker = broker_with_transport(Arc::new(Mutex::new(transport)));

    let wrong_type = broker.handle_request::<OtherRequest, Reply>(OtherRequest);
    assert_eq!(
        wrong_type.err().as_deref(),
        Some("Request message `GreetingRequest` has an unexpected Rust type")
    );

    let empty_name = broker.handle_request::<GreetingRequest, Reply>(GreetingRequest {
        name: String::new(),
    });
    assert_eq!(empty_name.err().as_deref(), Some("Name is required"));
}

#[test]
fn typed_handler_rejects_an_unexpected_response_name() {
    #[request_handler(UnexpectedResponseHandler, "GreetingRequest", "OtherReply")]
    fn handle_request(&self, request: Arc<GreetingRequest>) -> Result<Arc<Reply>, String> {
        GreetingHandler {}.handle_request(request)
    }

    let response = RequestHandler::handle_request(
        &UnexpectedResponseHandler {},
        Arc::new(GreetingRequest {
            name: "Sam".to_owned(),
        }),
    );
    assert_eq!(
        response.err().as_deref(),
        Some("Expected response message `OtherReply`, got `Reply`")
    );
}

#[test]
fn request_without_exit_transport_returns_error() {
    let response = Broker::new().handle_request::<StatusRequest, Reply>(StatusRequest);
    assert_eq!(
        response.err().as_deref(),
        Some("No exit transport registered for message: StatusRequest")
    );
}

#[test]
fn request_with_poisoned_exit_transport_returns_error() {
    let transport = Arc::new(Mutex::new(InMemoryTransport::new()));
    let _ = panic::catch_unwind(|| {
        let _guard = transport.lock().expect("transport should start unpoisoned");
        panic!("poison the transport mutex");
    });

    let broker = broker_with_transport(transport);
    let response = broker.handle_request::<StatusRequest, Reply>(StatusRequest);
    assert_eq!(
        response.err().as_deref(),
        Some("Exit transport lock is poisoned")
    );
}
