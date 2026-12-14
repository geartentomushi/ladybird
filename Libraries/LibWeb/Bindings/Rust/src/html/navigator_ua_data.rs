/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use core::ffi::c_void;

use ak::Utf16String;
use libjs_rust::api::Vm;

use crate::bindings::WebIdlResult;
use crate::bindings::conversions::CppInterface;
use crate::bindings::promise::{promise_from_abi, promise_realm, resolve_promise};
use crate::bindings::world::BrandedCallContext;
use crate::infra::json::utf16_string_of_utf8;
use crate::webdriver::json::{
    JsonNode, JsonNodeSteps, NODE_ARRAY, NODE_OBJECT, NODE_STRING, js_value_of_json_nodes, json_node_steps,
};

unsafe extern "C" {
    fn web_html_navigator_ua_data_brands(data: *mut c_void, context: *mut c_void, steps: JsonNodeSteps);
}

pub(crate) struct NavigatorUABrandVersion {
    pub(crate) brand: Option<Utf16String>,
    pub(crate) version: Option<Utf16String>,
}

pub(crate) fn brands(this: &CppInterface, _: &BrandedCallContext<'_>) -> WebIdlResult<Vec<NavigatorUABrandVersion>> {
    let mut result = None;
    let mut read_brands = |nodes: &[JsonNode<'_>]| {
        let mut nodes = nodes.iter();
        let array = nodes.next().expect("C++ lends the brands array");
        assert_eq!(array.kind, NODE_ARRAY);
        result = Some(
            (0..array.length)
                .map(|_| {
                    let object = nodes.next().expect("C++ lends every brand");
                    assert_eq!(object.kind, NODE_OBJECT);
                    let mut brand = NavigatorUABrandVersion {
                        brand: None,
                        version: None,
                    };
                    for _ in 0..object.length {
                        let member = nodes.next().expect("C++ lends every brand member");
                        assert_eq!(member.kind, NODE_STRING);
                        match member.key.as_slice() {
                            b"brand" => brand.brand = Some(utf16_string_of_utf8(member.string)),
                            b"version" => brand.version = Some(utf16_string_of_utf8(member.string)),
                            _ => unreachable!("unexpected brand member"),
                        }
                    }
                    brand
                })
                .collect(),
        );
    };
    let (context, steps) = json_node_steps(&mut read_brands);
    // SAFETY: The receiver is live and the steps are called before C++ returns.
    unsafe { web_html_navigator_ua_data_brands(this.cell().as_ptr(), context, steps) };
    Ok(result.expect("C++ lends the brands"))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_html_navigator_ua_data_resolve_promise(
    promise: *mut c_void,
    result: *const c_void,
    lend: unsafe extern "C" fn(*const c_void, *mut c_void, JsonNodeSteps),
) {
    let vm = Vm::of_this_thread();
    // SAFETY: C++ lends a live promise and result.
    let promise = unsafe { promise_from_abi(promise) };
    let realm = promise_realm(promise);
    let mut resolve = |nodes: &[JsonNode<'_>]| {
        let value = js_value_of_json_nodes(vm, realm, nodes, Some(realm.intrinsics().object_prototype(vm)));
        resolve_promise(vm, promise, value);
    };
    let (context, steps) = json_node_steps(&mut resolve);
    // SAFETY: The result and steps remain live for the synchronous call.
    unsafe { lend(result, context, steps) };
}
