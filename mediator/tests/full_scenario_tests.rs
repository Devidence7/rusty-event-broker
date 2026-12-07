use std::panic;
use std::sync::{Arc, Mutex};

use mediator::{Broker, InMemoryTransport};

use crate::common::full_scenario::requests::{
    A1Request, A2Request, B1Request, GenericResponse, NoTransportRequest,
};

mod common;

#[test]
fn multiple_transports_test() {
    let broker: Broker = common::full_scenario::setup();

    let a1_request = A1Request {
        name: "something".to_string(),
        age: 10,
    };

    let a2_request = A2Request {};
    let b1_request = B1Request {};
    let no_transport_request = NoTransportRequest {};

    let a1_response_result = broker.handle_request::<A1Request, GenericResponse>(a1_request);
    assert!(a1_response_result.is_ok());
    let a1_response = a1_response_result.unwrap();
    assert_eq!(a1_response.message_name(), "GenericResponseName");
    assert_eq!(
        a1_response
            .as_any()
            .downcast_ref::<GenericResponse>()
            .unwrap()
            .data,
        "A1RequestHandler: A1RequestName (something is 10)"
    );

    let a2_response_result = broker.handle_request::<A2Request, GenericResponse>(a2_request);
    assert!(a2_response_result.is_ok());
    let a2_response = a2_response_result.unwrap();
    assert_eq!(a2_response.message_name(), "GenericResponseName");
    assert_eq!(
        a2_response
            .as_any()
            .downcast_ref::<GenericResponse>()
            .unwrap()
            .data,
        "A2RequestHandler: A2RequestName"
    );

    let b1_response_result = broker.handle_request::<B1Request, GenericResponse>(b1_request);
    assert!(b1_response_result.is_ok());
    let b1_response = b1_response_result.unwrap();
    assert_eq!(b1_response.message_name(), "GenericResponseName");
    assert_eq!(
        b1_response
            .as_any()
            .downcast_ref::<GenericResponse>()
            .unwrap()
            .data,
        "B1RequestHandler: B1RequestName"
    );

    let no_transport_response_result =
        broker.handle_request::<NoTransportRequest, GenericResponse>(no_transport_request);
    assert!(no_transport_response_result.is_err());
    let no_transport_response = no_transport_response_result.err().unwrap();
    assert_eq!(
        no_transport_response,
        "No transport found for message: NoTransportRequestName"
    );
}

#[test]
fn request_without_exit_transport_returns_error() {
    let response = Broker::new().handle_request::<A2Request, GenericResponse>(A2Request {});

    assert_eq!(
        response.err().expect("a missing transport should fail"),
        "No exit transport registered for message: A2RequestName"
    );
}

#[test]
fn request_with_poisoned_exit_transport_returns_error() {
    let transport = Arc::new(Mutex::new(InMemoryTransport::new()));
    let result = panic::catch_unwind(|| {
        let _guard = transport.lock().expect("transport should start unpoisoned");
        panic!("poison the transport mutex");
    });
    assert!(result.is_err());

    let mut broker = Broker::new();
    broker.register_exit_transport(transport);
    let response = broker.handle_request::<A2Request, GenericResponse>(A2Request {});

    assert_eq!(
        response.err().expect("a poisoned transport should fail"),
        "Exit transport lock is poisoned"
    );
}
