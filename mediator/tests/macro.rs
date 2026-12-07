use mediator::MessageName;
use mediator_macros::message;

#[message(TestMessage)]
struct TestMessage {
    pub a: i32,
    pub b: i32,
}

#[test]
fn test_message() {
    let msg = TestMessage { a: 1, b: 2 };
    assert_eq!(msg.message_name(), "TestMessage");
    assert_eq!(msg.as_any().downcast_ref::<TestMessage>().unwrap().a, 1);
    assert_eq!(msg.as_any().downcast_ref::<TestMessage>().unwrap().b, 2);
}

#[test]
fn message_name_can_be_a_string_literal() {
    #[mediator::message("app.greet")]
    struct Greeting;

    assert_eq!(Greeting.message_name(), "app.greet");
    assert!(Greeting.as_any().is::<Greeting>());
}

mod readme_style {
    use std::any::Any;
    use std::sync::{Arc, Mutex};

    use mediator::{Broker, EntryTransport, InMemoryTransport, message, request_handler};

    #[message("A1RequestMessageName")]
    struct A1Request {
        name: String,
        age: u8,
    }

    #[message("A1ResponseMessageName")]
    struct A1Response {
        data: String,
    }

    #[request_handler(A1RequestHandler, "A1RequestMessageName", "A1ResponseMessageName")]
    fn handle_request(&self, request: Arc<A1Request>) -> Result<Arc<A1Response>, String> {
        if request.name.is_empty() {
            return Err("Name is required".to_owned());
        }
        Ok(Arc::new(A1Response {
            data: format!("{} is {}", request.name, request.age),
        }))
    }

    fn broker_with_handler(handler: impl mediator::RequestHandler) -> Broker {
        let mut transport = InMemoryTransport::new();
        transport.register_request_handler(Arc::new(handler));
        let mut broker = Broker::new();
        broker.register_exit_transport(Arc::new(Mutex::new(transport)));
        broker
    }

    #[test]
    fn dispatches_a_typed_handler_registered_by_message_name() {
        let broker = broker_with_handler(A1RequestHandler {});
        let response = broker
            .handle_request::<A1Request, A1Response>(A1Request {
                name: "Sam".to_owned(),
                age: 10,
            })
            .expect("the request should reach the generated handler");

        assert_eq!(response.message_name(), "A1ResponseMessageName");
        let response = response
            .as_any()
            .downcast_ref::<A1Response>()
            .expect("the response should preserve its concrete type");
        assert_eq!(response.data, "Sam is 10");
    }

    #[test]
    fn rejects_the_wrong_request_type_even_when_its_name_matches() {
        struct OtherRequest;

        impl mediator::MessageName for OtherRequest {
            fn message_name(&self) -> &'static str {
                "A1RequestMessageName"
            }

            fn as_any(&self) -> &dyn Any {
                self
            }
        }

        let broker = broker_with_handler(A1RequestHandler {});
        let result = broker.handle_request::<OtherRequest, A1Response>(OtherRequest);

        assert_eq!(
            result.err().as_deref(),
            Some("Request message `A1RequestMessageName` has an unexpected Rust type")
        );
    }

    #[test]
    fn rejects_an_unexpected_response_name() {
        #[request_handler(A1RequestHandler, "A1RequestMessageName", "OtherResponseName")]
        fn handle_request(&self, request: Arc<A1Request>) -> Result<Arc<A1Response>, String> {
            Ok(Arc::new(A1Response {
                data: request.name.clone(),
            }))
        }

        let broker = broker_with_handler(A1RequestHandler {});
        let result = broker.handle_request::<A1Request, A1Response>(A1Request {
            name: "Sam".to_owned(),
            age: 10,
        });

        assert_eq!(
            result.err().as_deref(),
            Some("Expected response message `OtherResponseName`, got `A1ResponseMessageName`")
        );
    }

    #[test]
    fn propagates_errors_from_the_typed_handler() {
        let broker = broker_with_handler(A1RequestHandler {});
        let result = broker.handle_request::<A1Request, A1Response>(A1Request {
            name: String::new(),
            age: 10,
        });

        assert_eq!(result.err().as_deref(), Some("Name is required"));
    }
}
