use std::any::Any;
use std::future::{Future, pending, poll_fn};
use std::panic;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use futures_lite::future::{block_on, race};
use futures_timer::Delay;
use mediator::integrations::InMemoryTransport;
use mediator::{
    AsyncEntryTransport, Broker, EntryTransport, MessageName, RequestHandler, message,
    message_handler, request_handler,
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
    let greeting = greeting
        .as_any()
        .downcast_ref::<Reply>()
        .expect("the response should preserve its concrete type");
    assert_eq!(greeting.0, "Hello, Sam");

    let status = broker
        .request::<StatusRequest, Reply>(StatusRequest)
        .expect("the request should reach the status handler");
    assert_eq!(status.0, "Ready");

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
fn async_deadline_cancels_the_pending_handler() {
    #[message]
    struct WaitingRequest {
        started: Arc<AtomicBool>,
        dropped: Arc<AtomicBool>,
    }

    impl Drop for WaitingRequest {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::SeqCst);
        }
    }

    #[request_handler(WaitingHandler, WaitingRequest, Reply)]
    async fn wait(&self, request: Arc<WaitingRequest>) -> Result<Arc<Reply>, String> {
        request.started.store(true, Ordering::SeqCst);
        pending().await
    }

    let mut transport = InMemoryTransport::new();
    transport.register_async_request_handler(Arc::new(WaitingHandler {}));
    let mut broker = Broker::new();
    broker.register_async_exit_transport(Arc::new(transport));

    let started = Arc::new(AtomicBool::new(false));
    let dropped = Arc::new(AtomicBool::new(false));
    let request = WaitingRequest {
        started: started.clone(),
        dropped: dropped.clone(),
    };
    let deadline =
        broker.handle_request_async_with_timeout::<_, Reply>(request, Duration::from_millis(100));
    let result = block_on(race(deadline, async {
        Delay::new(Duration::from_secs(5)).await;
        panic!("the request deadline did not wake the executor");
    }));

    assert_eq!(
        result.err().as_deref(),
        Some("Request timed out after 100ms")
    );
    assert!(started.load(Ordering::SeqCst));
    assert!(dropped.load(Ordering::SeqCst));
}

#[test]
fn sends_to_one_handler_and_publishes_to_all_subscribers() {
    #[message]
    struct Notice<T> {
        age: T,
        deliveries: Arc<Mutex<Vec<u8>>>,
    }

    #[message_handler(Recorder, Notice)]
    fn record(&self, notice: Arc<Notice<u8>>) -> Result<(), String> {
        notice.deliveries.lock().unwrap().push(notice.age);
        Ok(())
    }

    #[message_handler(AsyncRecorder, "Notice")]
    async fn record(&self, notice: Arc<Notice<u8>>) -> Result<(), String> {
        Recorder {}.record(notice)
    }

    #[message_handler(FailingSubscriber, Notice)]
    async fn reject(&self, _: Arc<Notice<u8>>) -> Result<(), String> {
        Err("subscriber failed".to_owned())
    }

    let deliveries = Arc::new(Mutex::new(Vec::new()));
    let notice = |age: u8| Notice {
        age,
        deliveries: deliveries.clone(),
    };
    let mut transport = InMemoryTransport::new();
    transport.register_message_handler(Arc::new(Recorder {}));
    transport.subscribe(Arc::new(Recorder {}));
    transport.subscribe(Arc::new(Recorder {}));
    let mut broker = broker_with_transport(Arc::new(Mutex::new(transport)));

    let mut async_transport = InMemoryTransport::new();
    async_transport.register_async_message_handler(Arc::new(AsyncRecorder {}));
    async_transport.subscribe_async(Arc::new(FailingSubscriber {}));
    async_transport.subscribe_async(Arc::new(AsyncRecorder {}));
    async_transport.subscribe_async(Arc::new(AsyncRecorder {}));
    broker.register_async_exit_transport(Arc::new(async_transport));

    broker.send(notice(42)).expect("sync send");
    broker.publish(notice(43)).expect("sync publish");
    block_on(async {
        broker.send_async(notice(44)).await.expect("async send");
        assert_eq!(
            broker.publish_async(notice(45)).await,
            Err("subscriber failed".to_owned())
        );
    });
    assert_eq!(*deliveries.lock().unwrap(), [42, 43, 43, 44, 45, 45]);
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
