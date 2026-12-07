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
