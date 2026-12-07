use std::sync::Arc;

use futures_lite::StreamExt;
use lapin::message::Delivery;
use lapin::options::{BasicAckOptions, BasicConsumeOptions, BasicNackOptions, BasicQosOptions};
use lapin::types::FieldTable;
use lapin::{BasicProperties, Channel, Consumer};

use crate::{AsyncMessageHandler, AsyncRequestHandler, MessageName};

use super::{
    REQUEST_ERROR, RabbitMqCodec, Route, amqp_error, decode_delivery, properties, publish,
};

pub(super) enum Handler {
    Request(Arc<dyn AsyncRequestHandler>),
    Message(Arc<dyn AsyncMessageHandler>),
}

pub struct RabbitMqConsumer {
    consumer: Consumer,
    channel: Channel,
    codec: Arc<RabbitMqCodec>,
    handler: Handler,
}

impl RabbitMqConsumer {
    pub(super) async fn new(
        channel: Channel,
        queue: &str,
        codec: Arc<RabbitMqCodec>,
        handler: Handler,
    ) -> Result<Self, String> {
        channel
            .basic_qos(1, BasicQosOptions::default())
            .await
            .map_err(amqp_error)?;
        let consumer = channel
            .basic_consume(
                queue,
                "",
                BasicConsumeOptions::default(),
                FieldTable::default(),
            )
            .await
            .map_err(amqp_error)?;
        Ok(Self {
            consumer,
            channel,
            codec,
            handler,
        })
    }

    pub async fn run(mut self) -> Result<(), String> {
        while let Some(delivery) = self.consumer.next().await {
            let delivery = delivery.map_err(amqp_error)?;
            match self.handle(&delivery).await {
                Ok(()) => {
                    if !delivery
                        .ack(BasicAckOptions::default())
                        .await
                        .map_err(amqp_error)?
                    {
                        return Err("RabbitMQ could not acknowledge the delivery".to_owned());
                    }
                }
                Err(error) => {
                    delivery
                        .nack(BasicNackOptions {
                            multiple: false,
                            requeue: error.requeue,
                        })
                        .await
                        .map_err(amqp_error)?;
                    return Err(error.message);
                }
            }
        }
        Ok(())
    }

    async fn handle(&self, delivery: &Delivery) -> Result<(), DeliveryError> {
        match &self.handler {
            Handler::Request(handler) => self.handle_request(delivery, handler.as_ref()).await,
            Handler::Message(handler) => {
                let message = self
                    .decode(delivery, handler.message_name())
                    .map_err(DeliveryError::reject)?;
                handler
                    .handle_message_async(message)
                    .await
                    .map_err(DeliveryError::reject)
            }
        }
    }

    async fn handle_request(
        &self,
        delivery: &Delivery,
        handler: &dyn AsyncRequestHandler,
    ) -> Result<(), DeliveryError> {
        let reply_queue = delivery.properties.reply_to().as_ref().ok_or_else(|| {
            DeliveryError::reject("RabbitMQ request is missing a reply queue".to_owned())
        })?;
        let correlation = delivery
            .properties
            .correlation_id()
            .as_ref()
            .ok_or_else(|| {
                DeliveryError::reject("RabbitMQ request is missing a correlation ID".to_owned())
            })?;
        let response = match self.decode(delivery, handler.message_name()) {
            Ok(message) => handler.handle_request_async(message).await,
            Err(error) => Err(error),
        };
        let encoded = response.and_then(|message| {
            let data = self.codec.encode(message.as_ref())?;
            Ok((data, properties(message.message_name())))
        });
        let (data, reply_properties) = match encoded {
            Ok(reply) => reply,
            Err(error) => (
                error.into_bytes(),
                BasicProperties::default().with_content_type(REQUEST_ERROR.into()),
            ),
        };
        // A caller may have timed out and already dropped its temporary queue.
        publish(
            &self.channel,
            Route::Reply(reply_queue.as_str()),
            &data,
            reply_properties.with_correlation_id(correlation.clone()),
        )
        .await
        .map_err(DeliveryError::retry)
    }

    fn decode(&self, delivery: &Delivery, expected: &str) -> Result<Arc<dyn MessageName>, String> {
        let message = decode_delivery(&self.codec, delivery)?;
        let actual = message.message_name();
        if actual != expected {
            return Err(format!(
                "Expected RabbitMQ message `{expected}`, got `{actual}`"
            ));
        }
        Ok(message)
    }
}

struct DeliveryError {
    message: String,
    requeue: bool,
}

impl DeliveryError {
    fn reject(message: String) -> Self {
        Self {
            message,
            requeue: false,
        }
    }

    fn retry(message: String) -> Self {
        Self {
            message,
            requeue: true,
        }
    }
}
