//! Zellij WASM entry points with a workaround for Unicode key decoding (Zellij #5812).

use std::cell::RefCell;
use std::collections::BTreeMap;

use zellij_tile::prelude::*;
use zellij_tile::shim::object_from_stdin;
use zellij_tile::shim::plugin_api::{
    action::ProtobufPluginConfiguration,
    event::{ProtobufEvent, ProtobufEventPayload},
    key::ProtobufMainKey,
    pipe_message::ProtobufPipeMessage,
};
use zellij_tile::shim::prost::Message;

use crate::State;

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn read<M: Message + Default>() -> M {
    let bytes: Vec<u8> = object_from_stdin().unwrap();
    M::decode(bytes.as_slice()).unwrap()
}

fn decode_event(raw: ProtobufEvent) -> Result<Event, &'static str> {
    let codepoint = match &raw.payload {
        Some(ProtobufEventPayload::KeyPayload(key)) => match key.main_key {
            Some(ProtobufMainKey::Char(codepoint)) => Some(codepoint),
            _ => None,
        },
        _ => None,
    };
    let mut event = raw.try_into()?;
    // The SDK narrows Char to u8. Keep the SDK's modifier conversion and restore
    // the original code point before any key bindings or widgets see the event.
    if let (Event::Key(key), Some(codepoint)) = (&mut event, codepoint) {
        let character = u32::try_from(codepoint).ok().and_then(char::from_u32)
            .ok_or("invalid Unicode key")?;
        key.bare_key = BareKey::Char(character);
    }
    Ok(event)
}

#[unsafe(no_mangle)]
fn load() {
    let config = BTreeMap::try_from(&read::<ProtobufPluginConfiguration>()).unwrap();
    STATE.with(|state| state.borrow_mut().load(config));
}

#[unsafe(no_mangle)]
pub fn update() -> bool {
    let Ok(event) = decode_event(read()) else { return false };
    STATE.with(|state| state.borrow_mut().update(event))
}

#[unsafe(no_mangle)]
pub fn pipe() -> bool {
    let message = read::<ProtobufPipeMessage>().try_into().unwrap();
    STATE.with(|state| state.borrow_mut().pipe(message))
}

#[unsafe(no_mangle)]
pub fn render(rows: i32, cols: i32) {
    STATE.with(|state| state.borrow_mut().render(rows as usize, cols as usize));
}

#[unsafe(no_mangle)]
pub fn plugin_version() {
    println!("{}", VERSION);
}
