use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use serde::{Serialize, de::DeserializeOwned};

use crate::MessageName;

use super::check_name;

type Encoder = fn(&dyn MessageName) -> Result<Vec<u8>, String>;
type Decoder = fn(&[u8]) -> Result<Arc<dyn MessageName>, String>;

#[derive(Default)]
pub struct RabbitMqCodec {
    codecs: HashMap<&'static str, (Encoder, Decoder)>,
}

impl RabbitMqCodec {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<T>(&mut self, message_name: &'static str) -> Result<(), String>
    where
        T: MessageName + Serialize + DeserializeOwned,
    {
        check_name("message name", message_name)?;
        match self.codecs.entry(message_name) {
            Entry::Vacant(entry) => {
                entry.insert((encode::<T>, decode::<T>));
                Ok(())
            }
            Entry::Occupied(_) => Err(format!(
                "A codec is already registered for `{message_name}`"
            )),
        }
    }

    pub(super) fn encode(&self, message: &dyn MessageName) -> Result<Vec<u8>, String> {
        let name = message.message_name();
        let (encode, _) = self
            .codecs
            .get(name)
            .ok_or_else(|| format!("No RabbitMQ codec registered for `{name}`"))?;
        encode(message).map_err(|error| format!("Cannot encode RabbitMQ message `{name}`: {error}"))
    }

    pub(super) fn decode(&self, name: &str, data: &[u8]) -> Result<Arc<dyn MessageName>, String> {
        let (_, decode) = self
            .codecs
            .get(name)
            .ok_or_else(|| format!("No RabbitMQ codec registered for `{name}`"))?;
        let message = decode(data)
            .map_err(|error| format!("Cannot decode RabbitMQ message `{name}`: {error}"))?;
        let decoded_name = message.message_name();
        if decoded_name != name {
            return Err(format!(
                "Decoded RabbitMQ message `{name}` as `{decoded_name}`"
            ));
        }
        Ok(message)
    }
}

fn encode<T: MessageName + Serialize>(message: &dyn MessageName) -> Result<Vec<u8>, String> {
    let message = message
        .as_any()
        .downcast_ref::<T>()
        .ok_or_else(|| "the message has an unexpected Rust type".to_owned())?;
    serde_json::to_vec(message).map_err(|error| error.to_string())
}

fn decode<T: MessageName + DeserializeOwned>(data: &[u8]) -> Result<Arc<dyn MessageName>, String> {
    let message = serde_json::from_slice::<T>(data).map_err(|error| error.to_string())?;
    Ok(Arc::new(message))
}
