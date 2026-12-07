mod codec;
mod consumer;

use std::sync::Arc;

use futures_lite::StreamExt;
use lapin::message::Delivery;
use lapin::options::{
    BasicAckOptions, BasicConsumeOptions, BasicPublishOptions, ConfirmSelectOptions,
    ExchangeDeclareOptions, QueueDeclareOptions,
};
use lapin::publisher_confirm::Confirmation;
use lapin::types::{AMQPValue, FieldTable, ShortString};
use lapin::{BasicProperties, Channel, Connection, ConnectionProperties, ExchangeKind, Queue};

use crate::{
    AsyncExitTransport, AsyncMessageHandler, AsyncRequestHandler, DeliveryFuture, MessageName,
    RequestFuture,
};

pub use codec::RabbitMqCodec;
pub use consumer::RabbitMqConsumer;

use consumer::Handler;

const JSON: &str = "application/json";
const REQUEST_ERROR: &str = "application/vnd.mediator.error";

pub struct RabbitMqTransport {
    connection: Connection,
    namespace: String,
    events: String,
    codec: Arc<RabbitMqCodec>,
}

impl RabbitMqTransport {
    pub async fn connect(
        address: &str,
        namespace: &str,
        codec: RabbitMqCodec,
    ) -> Result<Self, String> {
        check_name("namespace", namespace)?;
        if !namespace
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(
                "RabbitMQ namespace must use ASCII letters, digits, hyphens, or underscores"
                    .to_owned(),
            );
        }
        let events = format!("mediator.{namespace}.events");
        check_name("event exchange", &events)?;
        let connection = Connection::connect(address, ConnectionProperties::default())
            .await
            .map_err(amqp_error)?;
        let channel = connection.create_channel().await.map_err(amqp_error)?;
        channel
            .exchange_declare(
                &events,
                ExchangeKind::Direct,
                ExchangeDeclareOptions {
                    durable: true,
                    ..ExchangeDeclareOptions::default()
                },
                FieldTable::default(),
            )
            .await
            .map_err(amqp_error)?;
        Ok(Self {
            connection,
            namespace: namespace.to_owned(),
            events,
            codec: Arc::new(codec),
        })
    }

    pub async fn serve_requests(
        &self,
        handler: Arc<dyn AsyncRequestHandler>,
    ) -> Result<RabbitMqConsumer, String> {
        let queue = self.queue_name("request", handler.message_name())?;
        self.serve_queue(&queue, Handler::Request(handler)).await
    }

    pub async fn serve_messages(
        &self,
        handler: Arc<dyn AsyncMessageHandler>,
    ) -> Result<RabbitMqConsumer, String> {
        let queue = self.queue_name("send", handler.message_name())?;
        self.serve_queue(&queue, Handler::Message(handler)).await
    }

    pub async fn subscribe(
        &self,
        handler: Arc<dyn AsyncMessageHandler>,
    ) -> Result<RabbitMqConsumer, String> {
        let message_name = handler.message_name();
        check_name("message name", message_name)?;
        let channel = self.connection.create_channel().await.map_err(amqp_error)?;
        let queue = temporary_queue(&channel).await?;
        channel
            .queue_bind(
                queue.name().as_str(),
                &self.events,
                message_name,
                Default::default(),
                FieldTable::default(),
            )
            .await
            .map_err(amqp_error)?;
        RabbitMqConsumer::new(
            channel,
            queue.name().as_str(),
            Arc::clone(&self.codec),
            Handler::Message(handler),
        )
        .await
    }

    async fn serve_queue(&self, queue: &str, handler: Handler) -> Result<RabbitMqConsumer, String> {
        let channel = self.publishing_channel().await?;
        channel
            .queue_declare(
                queue,
                QueueDeclareOptions {
                    durable: true,
                    ..QueueDeclareOptions::default()
                },
                FieldTable::default(),
            )
            .await
            .map_err(amqp_error)?;
        RabbitMqConsumer::new(channel, queue, Arc::clone(&self.codec), handler).await
    }

    async fn publishing_channel(&self) -> Result<Channel, String> {
        let channel = self.connection.create_channel().await.map_err(amqp_error)?;
        channel
            .confirm_select(ConfirmSelectOptions::default())
            .await
            .map_err(amqp_error)?;
        Ok(channel)
    }

    fn queue_name(&self, operation: &str, message: &str) -> Result<String, String> {
        check_name("message name", message)?;
        let name = format!("mediator.{}.{operation}.{message}", self.namespace);
        check_name("queue name", &name)?;
        Ok(name)
    }

    async fn publish_message(
        &self,
        route: Route<'_>,
        message: &dyn MessageName,
    ) -> Result<(), String> {
        let payload = self.codec.encode(message)?;
        let channel = self.publishing_channel().await?;
        publish(
            &channel,
            route,
            &payload,
            properties(message.message_name()),
        )
        .await
    }

    async fn request(&self, message: &dyn MessageName) -> Result<Arc<dyn MessageName>, String> {
        let queue = self.queue_name("request", message.message_name())?;
        let payload = self.codec.encode(message)?;
        let channel = self.publishing_channel().await?;
        let replies = temporary_queue(&channel).await?;
        let mut consumer = channel
            .basic_consume(
                replies.name().as_str(),
                "",
                BasicConsumeOptions::default(),
                FieldTable::default(),
            )
            .await
            .map_err(amqp_error)?;
        // The server-generated callback queue name is unique for this request.
        let correlation = replies.name();
        publish(
            &channel,
            Route::Queue(&queue),
            &payload,
            properties(message.message_name())
                .with_reply_to(replies.name().clone())
                .with_correlation_id(correlation.clone()),
        )
        .await?;

        while let Some(delivery) = consumer.next().await {
            let delivery = delivery.map_err(amqp_error)?;
            if !delivery
                .ack(BasicAckOptions::default())
                .await
                .map_err(amqp_error)?
            {
                return Err("RabbitMQ could not acknowledge the reply".to_owned());
            }
            if delivery.properties.correlation_id().as_ref() != Some(correlation) {
                continue;
            }
            if delivery
                .properties
                .content_type()
                .as_ref()
                .map(ShortString::as_str)
                == Some(REQUEST_ERROR)
            {
                return Err(String::from_utf8_lossy(&delivery.data).into_owned());
            }
            return decode_delivery(&self.codec, &delivery);
        }
        Err("RabbitMQ reply consumer closed before receiving a response".to_owned())
    }
}

impl AsyncExitTransport for RabbitMqTransport {
    fn request_async(&self, message: Arc<dyn MessageName>) -> RequestFuture<'_> {
        Box::pin(async move { self.request(message.as_ref()).await })
    }

    fn send_async(&self, message: Arc<dyn MessageName>) -> DeliveryFuture<'_> {
        Box::pin(async move {
            let queue = self.queue_name("send", message.message_name())?;
            self.publish_message(Route::Queue(&queue), message.as_ref())
                .await
        })
    }

    fn publish_async(&self, message: Arc<dyn MessageName>) -> DeliveryFuture<'_> {
        Box::pin(async move {
            self.publish_message(
                Route::Event {
                    exchange: &self.events,
                    key: message.message_name(),
                },
                message.as_ref(),
            )
            .await
        })
    }
}

enum Route<'a> {
    Queue(&'a str),
    Reply(&'a str),
    Event { exchange: &'a str, key: &'a str },
}

async fn publish(
    channel: &Channel,
    route: Route<'_>,
    data: &[u8],
    properties: BasicProperties,
) -> Result<(), String> {
    let (exchange, key, mandatory) = match route {
        Route::Queue(key) => ("", key, true),
        Route::Reply(key) => ("", key, false),
        Route::Event { exchange, key } => (exchange, key, false),
    };
    let options = BasicPublishOptions {
        mandatory,
        ..BasicPublishOptions::default()
    };
    let confirmation = channel
        .basic_publish(exchange, key, options, data, properties)
        .await
        .map_err(amqp_error)?
        .await
        .map_err(amqp_error)?;
    match confirmation {
        Confirmation::Ack(None) => Ok(()),
        Confirmation::Ack(Some(returned)) => Err(format!(
            "RabbitMQ could not route `{key}`: {}",
            returned.reply_text
        )),
        Confirmation::Nack(_) => Err(format!("RabbitMQ rejected a publication to `{key}`")),
        Confirmation::NotRequested => {
            Err("RabbitMQ publish confirmation was not enabled".to_owned())
        }
    }
}

async fn temporary_queue(channel: &Channel) -> Result<Queue, String> {
    // Expiration also removes a reply queue if a request is dropped before basic_consume.
    let mut arguments = FieldTable::default();
    arguments.insert("x-expires".into(), AMQPValue::LongInt(60_000));
    channel
        .queue_declare(
            "",
            QueueDeclareOptions {
                exclusive: true,
                auto_delete: true,
                ..QueueDeclareOptions::default()
            },
            arguments,
        )
        .await
        .map_err(amqp_error)
}

fn properties(message_name: &str) -> BasicProperties {
    BasicProperties::default()
        .with_content_type(JSON.into())
        .with_type(message_name.into())
        .with_delivery_mode(2)
}

fn decode_delivery(
    codec: &RabbitMqCodec,
    delivery: &Delivery,
) -> Result<Arc<dyn MessageName>, String> {
    let name = delivery
        .properties
        .kind()
        .as_ref()
        .ok_or_else(|| "RabbitMQ delivery is missing a message name".to_owned())?;
    codec.decode(name.as_str(), &delivery.data)
}

fn check_name(label: &str, name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > u8::MAX as usize || name.contains('\0') {
        return Err(format!(
            "RabbitMQ {label} must contain 1–255 bytes without NUL"
        ));
    }
    Ok(())
}

fn amqp_error(error: lapin::Error) -> String {
    format!("RabbitMQ: {error}")
}
