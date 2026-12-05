use crate::bridge::{Bridge, decimal};
use gpui_shell::{HostError, HostModule, HostValue};
use voyager_app::chat::Chat;
use voyager_contract::conversation::Request;
use voyager_contract::operations;

pub fn module(chat: Chat) -> Result<HostModule, HostError> {
    let identity = chat.clone();
    let calls = chat.clone();
    Bridge::new(&operations::CONVERSATION)
        .component("Speech", crate::speech::component())
        .function("request_id", move |_| {
            Ok(HostValue::from(identity.request_id()))
        })
        .async_function("call", move |arguments| {
            let request: Request = serde_json::from_str(arguments.string(0)?)
                .map_err(|e| HostError::new(e.to_string()))?;
            let chat = calls.clone();
            Ok(async move {
                serde_json::to_string(&chat.call(request))
                    .map(HostValue::from)
                    .map_err(|e| HostError::new(e.to_string()))
            })
        })
        .async_function("snapshot", move |arguments| {
            let after = match arguments.get(0) {
                Some(HostValue::Null) => None,
                _ => Some(decimal(arguments, 0)?),
            };
            let chat = chat.clone();
            Ok(async move {
                serde_json::to_string(&chat.snapshot(after))
                    .map(HostValue::from)
                    .map_err(|e| HostError::new(e.to_string()))
            })
        })
        .finish()
}
