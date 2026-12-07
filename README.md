# RustyEventBroker

A Rust library for routing synchronous and asynchronous requests through pluggable transports.

This is a personal project for learning Rust and exploring the mediator pattern.

## Usage

Register a handler with the in-memory transport, then call `example().await` from an async context.

```rust
use std::sync::Arc;

use mediator::{AsyncEntryTransport, Broker, InMemoryTransport, message, request_handler};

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
async fn handle_request(&self, request: Arc<A1Request>) -> Result<Arc<A1Response>, String> {
    Ok(Arc::new(A1Response {
        data: format!("{} is {} years old", request.name, request.age),
    }))
}

async fn example() -> Result<(), String> {
    let mut transport = InMemoryTransport::new();
    transport.register_async_request_handler(Arc::new(A1RequestHandler {}));

    let mut broker = Broker::new();
    broker.register_async_exit_transport(Arc::new(transport));

    let request = A1Request { name: "Ada".into(), age: 42 };
    let response = broker.handle_request_async::<_, A1Response>(request).await?;
    assert_eq!(response.data, "Ada is 42 years old");
    Ok(())
}
```

For synchronous requests, declare the handler with `fn` and use `EntryTransport::register_request_handler`. Pass the transport as `Arc<Mutex<_>>` to `register_exit_transport`, then call `Broker::handle_request`.

Use `#[message]` to infer the routing name from the struct, or supply an explicit name when the name is shared across applications. `Broker::request` is the synchronous entry point for a typed response.

Use `handle_request_async_with_timeout` to limit how long a caller waits. For one-way messages, `#[message_handler(Handler, "MessageName")]` generates a handler from a `fn` or `async fn` that returns `Result<(), String>`. `send` targets one handler, and `publish` fans out to subscribers. Both have async variants.

### RabbitMQ

Enable the `rabbitmq` feature and register Serde message types with `RabbitMqCodec::register::<T>("MessageName")`. Use the same namespace on clients and workers when calling `RabbitMqTransport::connect`. Register the transport with `register_async_exit_transport` and drive each worker returned by `serve_requests`, `serve_messages`, or `subscribe` with `run().await`.

RabbitMQ confirms publication to the broker. A request timeout stops the caller from waiting for a reply, and the worker may still finish processing the request.

## Roadmap

- [x] Add handlers
- [x] Add request support
- [x] Add async request support
- [x] Add request timeout
- [x] Add publish support
- [x] Add send support
- [x] Improve message identification (macro?) and use as discriminator for handlers
- [x] Make handlers, messages the more simple and generic as possible. Create a macro to generate the boilerplate code.
- [x] Add transport support for in memory
- [x] Add transport support for RabbitMQ
- [ ] Think about routing preferences (e.g. prefer in memory over RabbitMQ, because of performance reasons)

## License

Licensed under the [MIT License](LICENSE).

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, shall be licensed as above, without any additional terms or conditions.
