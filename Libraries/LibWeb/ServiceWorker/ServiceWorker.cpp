/*
 * Copyright (c) 2024, Andrew Kaster <andrew@ladybird.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibGC/Heap.h>
#include <LibWeb/Bindings/MessagePort.h>
#include <LibWeb/HTML/EventNames.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/HTML/StructuredSerialize.h>
#include <LibWeb/HTML/WorkerAgentParent.h>
#include <LibWeb/ServiceWorker/Client.h>
#include <LibWeb/ServiceWorker/ServiceWorker.h>
#include <LibWeb/WebIDL/DOMException.h>

namespace Web::ServiceWorker {

GC_DEFINE_ALLOCATOR(ServiceWorker);

ServiceWorker::ServiceWorker(HTML::EnvironmentSettingsObject& settings, ServiceWorkerRecord* service_worker_record)
    : DOM::EventTarget()
    , m_relevant_settings_object(settings)
    , m_service_worker_record(service_worker_record)
{
}

ServiceWorker::~ServiceWorker() = default;

GC::Ref<ServiceWorker> ServiceWorker::create(HTML::EnvironmentSettingsObject& settings, ServiceWorkerRecord* service_worker_record)
{
    return GC::Heap::the().allocate<ServiceWorker>(settings, service_worker_record);
}

void ServiceWorker::visit_edges(Cell::Visitor& visitor)
{
    Base::visit_edges(visitor);
    visitor.visit(m_relevant_settings_object);
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworker-postmessage-message-transfer
WebIDL::ExceptionOr<void> ServiceWorker::post_message(JS::Realm& realm, JS::Value message, GC::RootVector<GC::Ref<JS::Object>> const& transfer)
{
    // 1. Let serviceWorker be the service worker represented by this.
    // 2. Let incumbentSettings be the incumbent settings object.
    // 3. Let incumbentGlobal be incumbentSettings's global object.
    // 4. Let serializeWithTransferResult be StructuredSerializeWithTransfer(message, options["transfer"]).
    //    Rethrow any exceptions.
    // 5. If the result of running the Should Skip Event algorithm with "message" and serviceWorker is true, then return.
    // 6. Run these substeps in parallel:
    //     1. If the result of running the Run Service Worker algorithm with serviceWorker is failure, then return.
    //     2. Queue a task on the DOM manipulation task source to run the following steps:
    //         ...
    //         7. Dispatch e at destination.
    if (m_state != ServiceWorkerState::Redundant && m_service_worker_record) {
        if (m_service_worker_record->state == ServiceWorkerState::Activated)
            m_service_worker_record->run_if_needed(*m_relevant_settings_object);
        if (m_service_worker_record->state == ServiceWorkerState::Activated
            && (!m_service_worker_record->agent || !m_service_worker_record->agent->dedicated_worker_thread_link()))
            return WebIDL::NetworkError::create("The installed service worker could not be started"_utf16);
    }
    auto serialized = TRY(HTML::structured_serialize_with_transfer(realm, message, transfer.span()));
    if (m_state != ServiceWorkerState::Redundant && m_service_worker_record) {
        if (auto& agent = m_service_worker_record->agent; agent && agent->dedicated_worker_thread_link()) {
            // The spec uses the incumbent settings object, but Chrome and Firefox use the receiver's
            // relevant settings object (WPT: service-workers/service-worker/navigate-window.https.html).
            auto& source = *m_relevant_settings_object;
            agent->service_worker_message_queued();
            agent->dedicated_worker_thread_link()->post_message_to_service_worker(ClientSnapshot::from_environment(source), source.origin(), move(serialized));
        }
    }
    return {};
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworker-postmessage-options
WebIDL::ExceptionOr<void> ServiceWorker::post_message(JS::Realm& realm, JS::Value message, Bindings::StructuredSerializeOptions const& options)
{
    // The postMessage(message, transfer) method steps are to run postMessage(message, options) with message and
    // options whose transfer is transfer.
    return post_message(realm, message, options.transfer);
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworker-scripturl
Utf16String ServiceWorker::script_url() const
{
    if (!m_service_worker_record)
        return {};

    auto serialized_url = m_service_worker_record->script_url.serialize();
    return Utf16String::from_ascii_without_validation(serialized_url.bytes());
}

#undef __ENUMERATE
#define __ENUMERATE(attribute_name, event_name)                           \
    void ServiceWorker::set_##attribute_name(WebIDL::CallbackType* value) \
    {                                                                     \
        set_event_handler_attribute(event_name, value);                   \
    }                                                                     \
    WebIDL::CallbackType* ServiceWorker::attribute_name()                 \
    {                                                                     \
        return event_handler_attribute(event_name);                       \
    }
ENUMERATE_SERVICE_WORKER_EVENT_HANDLERS(__ENUMERATE)
#undef __ENUMERATE

}
