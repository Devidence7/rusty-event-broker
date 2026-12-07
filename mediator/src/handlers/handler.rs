use std::sync::Arc;

use crate::MessageName;

pub trait RequestHandler: MessageName {
    fn handle_request(&self, request: Arc<dyn MessageName>)
    -> Result<Arc<dyn MessageName>, String>;
}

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
    let actual_request_name = request.message_name();
    if actual_request_name != request_name {
        return Err(format!(
            "Expected request message `{request_name}`, got `{actual_request_name}`"
        ));
    }
    let request = request
        .downcast_arc::<TRequest>()
        .ok_or_else(|| format!("Request message `{request_name}` has an unexpected Rust type"))?;

    let response = handler(request)?;
    let actual_response_name = response.message_name();
    if actual_response_name != response_name {
        return Err(format!(
            "Expected response message `{response_name}`, got `{actual_response_name}`"
        ));
    }
    Ok(response)
}
