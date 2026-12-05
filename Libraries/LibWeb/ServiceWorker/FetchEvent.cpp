/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/HashMap.h>
#include <AK/NeverDestroyed.h>
#include <LibCore/EventLoop.h>
#include <LibCore/ImmutableBytes.h>
#include <LibGC/Heap.h>
#include <LibGC/Root.h>
#include <LibJS/Runtime/Realm.h>
#include <LibJS/Runtime/TypedArray.h>
#include <LibWeb/Bindings/Wrappable.h>
#include <LibWeb/Fetch/Infrastructure/HTTP/Bodies.h>
#include <LibWeb/Fetch/Request.h>
#include <LibWeb/Fetch/Response.h>
#include <LibWeb/HTML/Scripting/TemporaryExecutionContext.h>
#include <LibWeb/HighResolutionTime/TimeOrigin.h>
#include <LibWeb/ServiceWorker/FetchEvent.h>
#include <LibWeb/Streams/ReadableStream.h>
#include <LibWeb/Streams/ReadableStreamDefaultReader.h>
#include <LibWeb/WebIDL/DOMException.h>

namespace Web::ServiceWorker {

using Fetch::Engine::FetchByteChannel;

class ResponseBodyProducer;

static auto& response_body_producers()
{
    static thread_local NeverDestroyed<HashMap<u64, GC::Root<ResponseBodyProducer>>> producers;
    return *producers;
}

class ResponseBodyProducerSink final : public Fetch::Engine::FetchByteChannelProducerSink {
public:
    explicit ResponseBodyProducerSink(u64 token)
        : m_loop(Core::EventLoop::current_weak())
        , m_token(token)
    {
    }

    virtual void grant_credit(u64) override;
    virtual void consumer_cancelled() override;

private:
    NonnullRefPtr<Core::WeakEventLoopReference> m_loop;
    u64 m_token;
};

class ResponseBodyProducer final : public Streams::ReadRequest {
    GC_CELL(ResponseBodyProducer, Streams::ReadRequest);
    GC_DECLARE_ALLOCATOR(ResponseBodyProducer);

public:
    static NonnullRefPtr<FetchByteChannel> start(Streams::ReadableStream& stream, GC::Ptr<GC::Function<void()>> on_finish)
    {
        static thread_local u64 next_token = 0;
        auto token = next_token++;
        auto reader = MUST(stream.get_a_reader());
        auto sink = adopt_ref(*new ResponseBodyProducerSink(token));
        auto channel = FetchByteChannel::create({ .low = 256 * KiB, .high = 1 * MiB }, move(sink));
        auto producer = GC::Heap::the().allocate<ResponseBodyProducer>(token, reader, channel, on_finish);
        response_body_producers().set(token, GC::make_root(producer));
        producer->schedule_pump();
        return channel;
    }

    ResponseBodyProducer(u64 token, GC::Ref<Streams::ReadableStreamDefaultReader> reader, NonnullRefPtr<FetchByteChannel> channel, GC::Ptr<GC::Function<void()>> on_finish)
        : m_token(token)
        , m_reader(reader)
        , m_channel(move(channel))
        , m_credit(m_channel->initial_credit())
        , m_on_finish(on_finish)
    {
    }

    void grant_credit(u64 count)
    {
        m_credit += count;
        schedule_pump();
    }

    void cancel()
    {
        m_stopped = true;
        HTML::TemporaryExecutionContext context { m_reader->closed_promise_realm(), HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
        WebIDL::mark_promise_as_handled(m_reader->cancel(JS::js_undefined()));
        finish();
    }

    void worker_closed()
    {
        if (!m_stopped)
            fail("Service worker closed before the response body finished"sv);
    }

private:
    void finish()
    {
        if (auto on_finish = exchange(m_on_finish, nullptr))
            on_finish->function()();
    }

    void fail(StringView message)
    {
        m_channel->error({ MUST(ByteBuffer::copy(message.bytes())) });
    }

    virtual void visit_edges(Visitor& visitor) override
    {
        Base::visit_edges(visitor);
        visitor.visit(m_reader);
        visitor.visit(m_on_finish);
    }

    void schedule_pump()
    {
        if (m_stopped || m_reading || m_pump_scheduled)
            return;
        m_pump_scheduled = true;
        Core::deferred_invoke([token = m_token] {
            if (auto producer = response_body_producers().get(token); producer.has_value())
                (*producer)->pump();
        });
    }

    void pump()
    {
        m_pump_scheduled = false;
        if (m_stopped)
            return;
        if (m_offset < m_chunk.size()) {
            auto count = min<size_t>(m_credit, m_chunk.size() - m_offset);
            if (!count)
                return;
            if (m_channel->write(m_chunk.slice(m_offset, count)) == FetchByteChannel::WriteResult::Rejected)
                return;
            m_credit -= count;
            m_offset += count;
            if (m_offset < m_chunk.size())
                return;
            m_chunk = {};
            m_offset = 0;
        }

        if (m_credit == 0)
            return;
        HTML::TemporaryExecutionContext context { m_reader->closed_promise_realm(), HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
        m_reading = true;
        m_reader->read_a_chunk(*this);
    }

    virtual void on_chunk(JS::Value chunk) override
    {
        m_reading = false;
        auto array = chunk.as_if<JS::Uint8Array>();
        if (!array) {
            m_stopped = true;
            fail("Service worker response body chunk is not a Uint8Array"sv);
            Core::deferred_invoke([token = m_token] {
                if (auto producer = response_body_producers().take(token); producer.has_value())
                    (*producer)->cancel();
            });
            return;
        }

        auto record = JS::make_typed_array_with_buffer_witness_record(*array, JS::ArrayBuffer::Order::SeqCst);
        if (!JS::is_typed_array_out_of_bounds(record))
            m_chunk = Core::ImmutableBytes::adopt(MUST(array->viewed_array_buffer()->copy_to_byte_buffer(array->byte_offset(), JS::typed_array_byte_length(record))));
        schedule_pump();
    }

    virtual void on_close() override
    {
        if (!m_stopped) {
            m_channel->close();
            finish();
            response_body_producers().remove(m_token);
        }
    }

    virtual void on_error(JS::Value) override
    {
        if (!m_stopped) {
            fail("Service worker response body stream failed"sv);
            finish();
            response_body_producers().remove(m_token);
        }
    }

    u64 m_token;
    GC::Ref<Streams::ReadableStreamDefaultReader> m_reader;
    NonnullRefPtr<FetchByteChannel> m_channel;
    size_t m_credit;
    GC::Ptr<GC::Function<void()>> m_on_finish;
    Core::ImmutableBytes m_chunk;
    size_t m_offset { 0 };
    bool m_reading { false };
    bool m_pump_scheduled { false };
    bool m_stopped { false };
};

GC_DEFINE_ALLOCATOR(ResponseBodyProducer);

void ResponseBodyProducerSink::grant_credit(u64 count)
{
    m_loop->deferred_invoke([token = m_token, count] {
        if (auto producer = response_body_producers().get(token); producer.has_value())
            (*producer)->grant_credit(count);
    });
}

void ResponseBodyProducerSink::consumer_cancelled()
{
    m_loop->deferred_invoke([token = m_token] {
        if (auto producer = response_body_producers().take(token); producer.has_value())
            (*producer)->cancel();
    });
}

void close_pending_response_body_producers()
{
    auto producers = move(response_body_producers());
    for (auto& entry : producers)
        entry.value->worker_closed();
}

GC_DEFINE_ALLOCATOR(FetchEvent);

GC::Ref<FetchEvent> FetchEvent::create(JS::Realm& realm, Utf16FlyString const& event_name, Init const& init)
{
    return GC::Heap::the().allocate<FetchEvent>(realm, event_name, ExtendableEventInit {}, init, HighResolutionTime::current_high_resolution_time(realm.global_object()));
}

// https://w3c.github.io/ServiceWorker/#dom-fetchevent-fetchevent
WebIDL::ExceptionOr<GC::Ref<FetchEvent>> FetchEvent::construct_impl(JS::Realm& realm, Utf16FlyString const& event_name, FetchEventInit const& event_init)
{
    Init init {
        .request = *event_init.request,
        .client_id = event_init.client_id.to_utf8(),
        .resulting_client_id = event_init.resulting_client_id.to_utf8(),
        .replaces_client_id = event_init.replaces_client_id.to_utf8(),
    };
    return GC::Heap::the().allocate<FetchEvent>(realm, event_name, event_init, init, HighResolutionTime::current_high_resolution_time(realm.global_object()));
}

FetchEvent::FetchEvent(JS::Realm& realm, Utf16FlyString const& event_name, ExtendableEventInit const& event_init, Init const& init, HighResolutionTime::DOMHighResTimeStamp time_stamp)
    : ExtendableEvent(event_name, event_init, time_stamp)
    , m_realm(realm)
    , m_request(init.request)
    , m_preload_response(init.preload_response ? GC::Ref { *init.preload_response } : WebIDL::create_resolved_promise(realm, JS::js_undefined()))
    , m_client_id(init.client_id)
    , m_resulting_client_id(init.resulting_client_id)
    , m_replaces_client_id(init.replaces_client_id)
    , m_handled(WebIDL::create_promise(realm))
{
    // NB: handled is rejected for every fetch the service worker does not respond to, which is not an error.
    WebIDL::mark_promise_as_handled(m_handled);
}

FetchEvent::~FetchEvent() = default;

void FetchEvent::visit_edges(Cell::Visitor& visitor)
{
    Base::visit_edges(visitor);
    visitor.visit(m_realm);
    visitor.visit(m_request);
    visitor.visit(m_preload_response);
    visitor.visit(m_preload_cleanup);
    visitor.visit(m_handled);
    visitor.visit(m_on_response);
}

// https://w3c.github.io/ServiceWorker/#dom-fetchevent-respondwith
WebIDL::ExceptionOr<void> FetchEvent::respond_with(GC::Ref<WebIDL::Promise> response_promise)
{
    // 1. Let event be this.
    // 2. If event's dispatch flag is unset, throw an "InvalidStateError" DOMException.
    if (!dispatched())
        return WebIDL::InvalidStateError::create("respondWith() can only be called while the event is dispatched"_utf16);

    // 3. If event's respond-with entered flag is set, throw an "InvalidStateError" DOMException.
    if (m_respond_with_entered)
        return WebIDL::InvalidStateError::create("respondWith() has already been called"_utf16);

    // 4. Add lifetime promise r to event.
    TRY(wait_until(response_promise));

    // 5. Set event's stop propagation flag and stop immediate propagation flag.
    stop_immediate_propagation();

    // 6. Set event's respond-with entered flag.
    m_respond_with_entered = true;

    // 7. Set event's wait to respond flag.
    m_wait_to_respond = true;

    // 9. Upon rejection of r:
    auto on_rejected = GC::create_function(GC::Heap::the(), GC::captures(*this), [](FetchEvent& self, JS::Value) -> WebIDL::ExceptionOr<JS::Value> {
        // 1. Set event's respond-with error flag.
        self.m_respond_with_error = true;

        // 2. Unset event's wait to respond flag.
        self.set_potential_response(nullptr);
        return JS::js_undefined();
    });

    // 10. Upon fulfillment of r with response:
    auto on_fulfilled = GC::create_function(GC::Heap::the(), GC::captures(*this), [](FetchEvent& self, JS::Value value) -> WebIDL::ExceptionOr<JS::Value> {
        // 1. If response is not a Response object, then set the respond-with error flag.
        auto* response = value.is_object() ? Bindings::impl_from<Fetch::Response>(&value.as_object()) : nullptr;
        if (!response) {
            self.m_respond_with_error = true;
            self.set_potential_response(nullptr);
            return JS::js_undefined();
        }

        // 2. Else:
        //    1. If response is disturbed or locked, then set the respond-with error flag.
        auto response_view = response->response();
        // NB: An opaque response hides its body, which the client still needs.
        auto body = response_view->unsafe_response()->body();
        if (body && (body->stream()->is_disturbed() || body->stream()->is_locked())) {
            self.m_respond_with_error = true;
            self.set_potential_response(nullptr);
            return JS::js_undefined();
        }

        //    2. Let potentialResponse be a copy of response's associated response, except for its body.
        auto potential_response = response_view->record()->clone();
        //    3. If response's body is non-null, run these substeps: [enqueue its chunks into a new body]
        if (body) {
            GC::Ptr<GC::Function<void()>> on_finish;
            if (self.m_preload_cleanup)
                on_finish = GC::create_function(self.heap(), GC::captures(self), [](FetchEvent& event) { event.finish_preload(); });
            potential_response->set_body(Fetch::Infrastructure::ResponseBody { ResponseBodyProducer::start(*body->stream(), on_finish), body->length() });
        }

        //    4. Set event's potential response to potentialResponse.
        // 3. Unset event's wait to respond flag.
        self.set_potential_response(move(potential_response));
        return JS::js_undefined();
    });

    WebIDL::react_to_promise(response_promise, on_fulfilled, on_rejected);
    return {};
}

void FetchEvent::set_potential_response(RefPtr<Fetch::Infrastructure::Response> response)
{
    if (!response || !response->body().has_value())
        finish_preload();
    m_potential_response = move(response);
    m_wait_to_respond = false;
    if (auto on_response = exchange(m_on_response, nullptr))
        respond(*on_response);
}

void FetchEvent::finish_preload()
{
    auto cleanup = exchange(m_preload_cleanup, nullptr);
    if (!cleanup || m_preload_response_accessed)
        return;
    wait_for_extend_lifetime_promises(*m_realm, GC::create_function(heap(), GC::captures(*this, cleanup), [](auto& event, auto& cleanup, bool) {
        if (!event.m_preload_response_accessed)
            cleanup->function()();
    }));
}

// https://w3c.github.io/ServiceWorker/#handle-fetch (steps 24.4 and on)
void FetchEvent::wait_for_response(OnResponse on_response)
{
    // If e's respond-with entered flag is unset: reject eventHandled with a "NetworkError" DOMException, and HTTP
    // fetch goes on without the service worker.
    if (!m_respond_with_entered) {
        if (auto cleanup = exchange(m_preload_cleanup, nullptr))
            cleanup->function()();
        HTML::TemporaryExecutionContext context { *m_realm, HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
        WebIDL::reject_promise(*m_realm, m_handled, WebIDL::NetworkError::create("The service worker did not respond"_utf16));

        // If eventCanceled is true, return a network error.
        if (cancelled()) {
            on_response->function()(Fetch::Infrastructure::Response::network_error("The service worker canceled the fetch event"_string));
            return;
        }
        on_response->function()(nullptr);
        return;
    }

    // Wait for task to have executed or for parallelQueue to have its wait to respond flag unset.
    if (m_wait_to_respond) {
        m_on_response = on_response;
        return;
    }
    respond(on_response);
}

void FetchEvent::respond(OnResponse on_response)
{
    HTML::TemporaryExecutionContext context { *m_realm, HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
    // If respondWithEntered is true and e's respond-with error flag is set, return a network error.
    if (m_respond_with_error || !m_potential_response) {
        WebIDL::reject_promise(*m_realm, m_handled, WebIDL::NetworkError::create("The service worker's response failed"_utf16));
        on_response->function()(Fetch::Infrastructure::Response::network_error("The service worker's response failed"_string));
        return;
    }

    // Return response, resolving eventHandled once it is used.
    // NB: The response is reference counted without atomics, so this thread lets go of it as it hands it over.
    WebIDL::resolve_promise(*m_realm, m_handled, JS::js_undefined());
    on_response->function()(exchange(m_potential_response, nullptr));
}

}
