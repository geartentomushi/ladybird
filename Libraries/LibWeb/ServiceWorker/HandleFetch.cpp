/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibGC/Function.h>
#include <LibHTTP/HeaderList.h>
#include <LibWeb/Fetch/Infrastructure/FetchController.h>
#include <LibWeb/HTML/WorkerAgentParent.h>
#include <LibWeb/ServiceWorker/HandleFetch.h>
#include <LibWeb/ServiceWorker/ServiceWorkerRecord.h>

namespace Web::ServiceWorker {

// https://w3c.github.io/ServiceWorker/#handle-fetch
void handle_fetch(GC::Ref<Fetch::Infrastructure::FetchController> controller, NonnullRefPtr<Fetch::Infrastructure::Request> request)
{
    // NB: The agent that started the fetch decided as it started that the client's active service worker handles the
    //     request, the steps up to queueing the fetch event on the worker.
    auto const& active_worker = controller->service_worker_to_handle_fetch();

    // AD-HOC: A worker that is gone or no longer activated cannot handle the request, which goes on to the network.
    if (!active_worker || !active_worker->agent || active_worker->state != ServiceWorkerState::Activated) {
        controller->resolve_service_worker_fetch(nullptr);
        return;
    }

    // NB: The request crosses over to the worker's thread, so it gets a copy of its own, sharing nothing that is
    //     reference counted without atomics.
    auto request_for_worker = request->clone();
    if (auto const& overrides = request_for_worker->generated_header_overrides()) {
        auto overrides_copy = HTTP::HeaderList::create();
        for (auto const& header : *overrides)
            overrides_copy->append(header);
        request_for_worker->set_generated_header_overrides(move(overrides_copy));
    }
    active_worker->agent->dispatch_service_worker_fetch_event(move(request_for_worker), controller->service_worker_client_id(), GC::create_function(GC::Heap::the(), GC::captures(controller), [](GC::Ref<Fetch::Infrastructure::FetchController>& controller, RefPtr<Fetch::Infrastructure::Response> response) {
        controller->resolve_service_worker_fetch(move(response));
    }));
}

}
