use std::future::Future;
use std::sync::Arc;

use crate::api::MessageName;

#[doc(hidden)]
pub fn __handle_typed_request<TRequest, TResponse>(
    request: Arc<dyn MessageName>,
    request_name: &str,
    response_name: &str,
    handler: impl FnOnce(Arc<TRequest>) -> Result<Arc<TResponse>, String>,
) -> Result<Arc<dyn MessageName>, String>
where
    TRequest: MessageName,
    TResponse: MessageName,
{
    let request = downcast_request(request, request_name)?;
    validate_response(handler(request)?, response_name)
}

#[doc(hidden)]
pub async fn __handle_typed_request_async<TRequest, TResponse, F>(
    request: Arc<dyn MessageName>,
    request_name: &str,
    response_name: &str,
    handler: impl FnOnce(Arc<TRequest>) -> F,
) -> Result<Arc<dyn MessageName>, String>
where
    TRequest: MessageName,
    TResponse: MessageName,
    F: Future<Output = Result<Arc<TResponse>, String>> + Send,
{
    let request = downcast_request(request, request_name)?;
    validate_response(handler(request).await?, response_name)
}

#[doc(hidden)]
pub fn __handle_typed_message<TMessage: MessageName>(
    message: Arc<dyn MessageName>,
    message_name: &str,
    handler: impl FnOnce(Arc<TMessage>) -> Result<(), String>,
) -> Result<(), String> {
    handler(downcast_message(message, message_name)?)
}

#[doc(hidden)]
pub async fn __handle_typed_message_async<TMessage, F>(
    message: Arc<dyn MessageName>,
    message_name: &str,
    handler: impl FnOnce(Arc<TMessage>) -> F,
) -> Result<(), String>
where
    TMessage: MessageName,
    F: Future<Output = Result<(), String>> + Send,
{
    handler(downcast_message(message, message_name)?).await
}

fn downcast_request<TRequest: MessageName>(
    request: Arc<dyn MessageName>,
    request_name: &str,
) -> Result<Arc<TRequest>, String> {
    let actual_request_name = request.message_name();
    if actual_request_name != request_name {
        return Err(format!(
            "Expected request message `{request_name}`, got `{actual_request_name}`"
        ));
    }
    request
        .downcast_arc::<TRequest>()
        .ok_or_else(|| format!("Request message `{request_name}` has an unexpected Rust type"))
}

fn downcast_message<TMessage: MessageName>(
    message: Arc<dyn MessageName>,
    message_name: &str,
) -> Result<Arc<TMessage>, String> {
    let actual_name = message.message_name();
    if actual_name != message_name {
        return Err(format!(
            "Expected message `{message_name}`, got `{actual_name}`"
        ));
    }
    message
        .downcast_arc::<TMessage>()
        .ok_or_else(|| format!("Message `{message_name}` has an unexpected Rust type"))
}

fn validate_response(
    response: Arc<dyn MessageName>,
    response_name: &str,
) -> Result<Arc<dyn MessageName>, String> {
    let actual_response_name = response.message_name();
    if actual_response_name != response_name {
        return Err(format!(
            "Expected response message `{response_name}`, got `{actual_response_name}`"
        ));
    }
    Ok(response)
}
