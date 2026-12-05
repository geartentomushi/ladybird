/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibGC/Heap.h>
#include <LibHTTP/HTTP.h>
#include <LibHTTP/Header.h>
#include <LibJS/Runtime/Error.h>
#include <LibJS/Runtime/Intrinsics.h>
#include <LibJS/Runtime/PrimitiveString.h>
#include <LibJS/Runtime/VM.h>
#include <LibTextCodec/Decoder.h>
#include <LibTextCodec/Encoder.h>
#include <LibWeb/ServiceWorker/NavigationPreloadManager.h>
#include <LibWeb/WebIDL/DOMException.h>

namespace Web::ServiceWorker {

GC_DEFINE_ALLOCATOR(NavigationPreloadManager);

GC::Ref<NavigationPreloadManager> NavigationPreloadManager::create(Registration const& registration)
{
    return GC::Heap::the().allocate<NavigationPreloadManager>(registration);
}

NavigationPreloadManager::NavigationPreloadManager(Registration const& registration)
    : m_registration(registration)
{
}

NavigationPreloadManager::~NavigationPreloadManager() = default;

bool NavigationPreloadManager::check_active_worker(GC::Ref<WebIDL::Promise> promise) const
{
    if (m_registration->navigation_preload_settings().has_active_worker())
        return true;
    WebIDL::reject_promise(WebIDL::promise_realm(promise), promise, WebIDL::InvalidStateError::create("Navigation preload requires an active service worker"_utf16));
    return false;
}

// https://w3c.github.io/ServiceWorker/#navigation-preload-manager-enable
void NavigationPreloadManager::enable(GC::Ref<WebIDL::Promise> promise)
{
    set_enabled(true, promise);
}

// https://w3c.github.io/ServiceWorker/#navigation-preload-manager-disable
void NavigationPreloadManager::disable(GC::Ref<WebIDL::Promise> promise)
{
    set_enabled(false, promise);
}

void NavigationPreloadManager::set_enabled(bool enabled, GC::Ref<WebIDL::Promise> promise)
{
    if (!check_active_worker(promise))
        return;
    m_registration->navigation_preload_settings().set_enabled(enabled);
    WebIDL::resolve_promise(WebIDL::promise_realm(promise), promise, JS::js_undefined());
}

// https://w3c.github.io/ServiceWorker/#navigation-preload-manager-setheadervalue
void NavigationPreloadManager::set_header_value(String const& value, GC::Ref<WebIDL::Promise> promise)
{
    auto& realm = WebIDL::promise_realm(promise);
    auto encoded_value = TextCodec::isomorphic_encode(value.bytes_as_string_view());
    auto header_value = encoded_value.view().trim(HTTP::HTTP_TAB_OR_SPACE);
    if (!HTTP::is_header_value(header_value)) {
        WebIDL::reject_promise(realm, promise, JS::TypeError::create(realm, "Invalid navigation preload header value"_utf16));
        return;
    }
    if (!check_active_worker(promise))
        return;
    m_registration->navigation_preload_settings().set_header_value(ByteString { header_value });
    WebIDL::resolve_promise(realm, promise, JS::js_undefined());
}

// https://w3c.github.io/ServiceWorker/#navigation-preload-manager-getstate
void NavigationPreloadManager::get_state(GC::Ref<WebIDL::Promise> promise)
{
    auto& realm = WebIDL::promise_realm(promise);
    auto state = m_registration->navigation_preload_settings().state();
    auto result = JS::Object::create(realm, realm.intrinsics().object_prototype());
    MUST(result->create_data_property_or_throw("enabled"_utf16_fly_string, JS::Value(state.enabled)));
    auto& vm = realm.vm();
    MUST(result->create_data_property_or_throw("headerValue"_utf16_fly_string, JS::PrimitiveString::create(vm, TextCodec::isomorphic_decode_to_utf16(state.header_value))));
    WebIDL::resolve_promise(realm, promise, result);
}

}
