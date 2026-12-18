/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use core::ffi::c_void;

use ak::Span;
use libjs_rust::api::{ArrayBuffer, ArrayBufferShared, Must, Object, PrimitiveString, PropertyKey, Value, Vm};

use crate::bindings::lent_string::LentUtf16String;
use crate::bindings::promise::promise_from_abi;
use crate::bindings::world::StoredPromise;
use crate::webdriver::json::{JsonNode, JsonNodeSteps, js_value_of_json_nodes, json_node_steps};

#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_webcodecs_resolve_video_decoder_support(
    promise: *mut c_void,
    supported: bool,
    codec: LentUtf16String<'_>,
    description: Span<'_, u8>,
    has_description: bool,
    config: *const c_void,
    lend: unsafe extern "C" fn(*const c_void, *mut c_void, JsonNodeSteps),
) {
    let vm = Vm::of_this_thread();
    // SAFETY: C++ lends a live promise.
    let promise = StoredPromise::from(unsafe { promise_from_abi(promise) });
    let realm = promise.realm();
    let prototype = Some(realm.intrinsics().object_prototype(vm));
    let mut resolve = |nodes: &[JsonNode<'_>]| {
        let config = js_value_of_json_nodes(vm, realm, nodes, prototype);
        let codec = Value::from_string(PrimitiveString::create(vm, codec.to_utf16_string()));
        config
            .as_object()
            .create_data_property_or_throw(vm, &PropertyKey::from_utf8("codec"), codec)
            .must();
        if has_description {
            let buffer = ArrayBuffer::create_from_bytes(vm, realm, description.as_slice(), ArrayBufferShared::No);
            config
                .as_object()
                .create_data_property_or_throw(
                    vm,
                    &PropertyKey::from_utf8("description"),
                    Value::from_object(buffer.upcast::<Object>()),
                )
                .must();
        }
        let support = Object::create(vm, realm, prototype);
        support
            .create_data_property_or_throw(vm, &PropertyKey::from_utf8("config"), config)
            .must();
        support
            .create_data_property_or_throw(vm, &PropertyKey::from_utf8("supported"), Value::from_bool(supported))
            .must();
        promise.resolve(vm, Value::from_object(support));
    };
    let (context, steps) = json_node_steps(&mut resolve);
    // SAFETY: The configuration is live and C++ runs the steps before returning.
    unsafe { lend(config, context, steps) };
}
