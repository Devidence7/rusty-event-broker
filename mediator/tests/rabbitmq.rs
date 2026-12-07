#![cfg(feature = "rabbitmq")]

use std::env;
use std::future::Future;
use std::panic;
use std::process;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_lite::future::{block_on, race, zip};
use futures_timer::Delay;
use lapin::options::{ExchangeDeleteOptions, QueueDeleteOptions};
use lapin::{Connection, ConnectionProperties};
use serde::{Deserialize, Serialize};

use mediator::integrations::{RabbitMqCodec, RabbitMqTransport};
use mediator::{
    AsyncMessageHandler, Broker, DeliveryFuture, MessageName, message, request_handler,
};

#[message("echo")]
#[derive(Serialize, Deserialize)]
struct Echo(u32);

#[message("reply")]
#[derive(Debug, Serialize, Deserialize)]
struct Reply(u32);

#[message("event")]
#[derive(Serialize, Deserialize)]
struct Event(u32);

const REJECTED_VALUE: u32 = 20;
const SLOW_VALUE: u32 = 21;

#[request_handler(EchoHandler, "echo", "reply")]
async fn echo(&self, request: Arc<Echo>) -> Result<Arc<Reply>, String> {
    match request.0 {
        REJECTED_VALUE => return Err("request was rejected".to_owned()),
        SLOW_VALUE => Delay::new(Duration::from_millis(200)).await,
        _ => {}
    }
    Ok(Arc::new(Reply(request.0)))
}

#[message("event")]
struct Recorder(Arc<AtomicUsize>);

impl AsyncMessageHandler for Recorder {
    fn handle_message_async(&self, message: Arc<dyn MessageName>) -> DeliveryFuture<'_> {
        Box::pin(async move {
            let event = message
                .as_any()
                .downcast_ref::<Event>()
                .ok_or("unexpected event type")?;
            assert_eq!(event.0, 42);
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    }
}

#[test]
#[ignore = "requires MEDIATOR_RABBITMQ_URL and permission to create and delete queues and exchanges"]
fn rabbitmq_correlates_requests_and_delivers_one_way_messages() {
    let address = env::var("MEDIATOR_RABBITMQ_URL").expect("set MEDIATOR_RABBITMQ_URL");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock before Unix epoch");
    let namespace = format!("test-{}-{}", process::id(), now.as_nanos());

    let result = panic::catch_unwind(|| block_on(with_deadline(round_trip(&address, &namespace))));
    let cleanup = block_on(with_deadline(remove_topology(&address, &namespace)));
    result
        .unwrap_or_else(|panic| panic::resume_unwind(panic))
        .expect("RabbitMQ round trip");
    cleanup.expect("remove RabbitMQ test queues and exchange");
}

async fn round_trip(address: &str, namespace: &str) -> Result<(), String> {
    fn codec() -> Result<RabbitMqCodec, String> {
        let mut codec = RabbitMqCodec::new();
        codec.register::<Echo>("echo")?;
        codec.register::<Reply>("reply")?;
        codec.register::<Event>("event")?;
        Ok(codec)
    }

    let server = RabbitMqTransport::connect(address, namespace, codec()?).await?;
    let client = RabbitMqTransport::connect(address, namespace, codec()?).await?;
    let mut broker = Broker::new();
    broker.register_async_exit_transport(Arc::new(client));

    let rpc = server.serve_requests(Arc::new(EchoHandler {})).await?;
    let sent = Arc::new(AtomicUsize::new(0));
    let published1 = Arc::new(AtomicUsize::new(0));
    let published2 = Arc::new(AtomicUsize::new(0));
    let direct = server
        .serve_messages(Arc::new(Recorder(sent.clone())))
        .await?;
    let fanout1 = server
        .subscribe(Arc::new(Recorder(published1.clone())))
        .await?;
    let fanout2 = server
        .subscribe(Arc::new(Recorder(published2.clone())))
        .await?;

    let operations = async {
        let (first, second) = zip(
            broker.handle_request_async::<_, Reply>(Echo(42)),
            broker.handle_request_async::<_, Reply>(Echo(84)),
        )
        .await;
        assert_eq!((first?.0, second?.0), (42, 84));

        let failure = broker
            .handle_request_async::<_, Reply>(Echo(REJECTED_VALUE))
            .await
            .unwrap_err();
        assert_eq!(failure, "request was rejected");
        let timeout = broker
            .handle_request_async_with_timeout::<_, Reply>(
                Echo(SLOW_VALUE),
                Duration::from_millis(50),
            )
            .await
            .unwrap_err();
        assert!(timeout.contains("timed out"));
        assert_eq!(
            broker.handle_request_async::<_, Reply>(Echo(43)).await?.0,
            43
        );

        let unrouted = broker.send_async(Echo(42)).await.unwrap_err();
        assert!(unrouted.contains("could not route"));
        broker.send_async(Event(42)).await?;
        broker.publish_async(Event(42)).await?;
        let counts = || [&sent, &published1, &published2].map(|count| count.load(Ordering::SeqCst));
        while counts().contains(&0) {
            Delay::new(Duration::from_millis(10)).await;
        }
        assert_eq!(counts(), [1, 1, 1]);
        Ok(())
    };

    let workers = async {
        race(
            race(rpc.run(), direct.run()),
            race(fanout1.run(), fanout2.run()),
        )
        .await?;
        Err("RabbitMQ test worker stopped before operations completed".to_owned())
    };
    race(operations, workers).await
}

async fn remove_topology(address: &str, namespace: &str) -> Result<(), String> {
    let connection = Connection::connect(address, ConnectionProperties::default())
        .await
        .map_err(|error| error.to_string())?;
    let channel = connection
        .create_channel()
        .await
        .map_err(|error| error.to_string())?;
    for queue in ["request.echo", "send.event"] {
        channel
            .queue_delete(
                &format!("mediator.{namespace}.{queue}"),
                QueueDeleteOptions::default(),
            )
            .await
            .map_err(|error| error.to_string())?;
    }
    channel
        .exchange_delete(
            &format!("mediator.{namespace}.events"),
            ExchangeDeleteOptions::default(),
        )
        .await
        .map_err(|error| error.to_string())
}

async fn with_deadline(work: impl Future<Output = Result<(), String>>) -> Result<(), String> {
    race(work, async {
        Delay::new(Duration::from_secs(8)).await;
        Err("RabbitMQ integration test deadline exceeded".to_owned())
    })
    .await
}
