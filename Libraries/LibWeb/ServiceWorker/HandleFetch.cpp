/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibGC/Function.h>
#include <LibHTTP/HeaderList.h>
#include <LibWeb/Fetch/Infrastructure/FetchController.h>
#include <LibWeb/HTML/WorkerAgentParent.h>
#include <LibWeb/Page/Page.h>
#include <LibWeb/ServiceWorker/HandleFetch.h>
#include <LibWeb/ServiceWorker/ServiceWorkerRecord.h>

namespace Web::ServiceWorker {

// NB: The request crosses over to another thread, so it gets a copy of its own, sharing nothing that is reference counted
//     without atomics.
static NonnullRefPtr<Fetch::Infrastructure::Request> copy_of_request_for_another_thread(Fetch::Infrastructure::Request const& request)
{
    auto copy = request.clone();
    if (auto const& overrides = copy->generated_header_overrides()) {
        auto overrides_copy = HTTP::HeaderList::create();
        for (auto const& header : *overrides)
            overrides_copy->append(header);
        copy->set_generated_header_overrides(move(overrides_copy));
    }
    return copy;
}

// https://w3c.github.io/ServiceWorker/#handle-fetch
void handle_fetch(GC::Ref<Fetch::Infrastructure::FetchController> controller, NonnullRefPtr<Fetch::Infrastructure::Request> request)
{
    // NB: The agent that started the fetch decided as it started that the client's active service worker handles the
    //     request, the steps up to queueing the fetch event on the worker.
    auto on_response = GC::create_function(GC::Heap::the(), GC::captures(controller), [](GC::Ref<Fetch::Infrastructure::FetchController>& controller, RefPtr<Fetch::Infrastructure::Response> response) {
        controller->resolve_service_worker_fetch(move(response));
    });

    if (controller->hands_fetch_to_owners_service_worker()) {
        controller->page()->client().hand_fetch_to_owners_service_worker(copy_of_request_for_another_thread(request), controller->service_worker_client_id(), controller->is_dedicated_worker_script_fetch(), on_response);
        return;
    }

    auto const& active_worker = controller->service_worker_to_handle_fetch();

    // AD-HOC: A worker that is gone or no longer activated cannot handle the request, which goes on to the network.
    if (!active_worker || !active_worker->agent || active_worker->state != ServiceWorkerState::Activated) {
        controller->resolve_service_worker_fetch(nullptr);
        return;
    }

    auto request_for_worker = copy_of_request_for_another_thread(request);

    // AD-HOC: A request that followed redirects reaches the worker as a request for the URL the redirects led to, which
    //         is what the worker's event.request.url reports in other engines and what WPT's navigation-redirect tests
    //         expect, rather than the request's first URL.
    if (request_for_worker->url_list().size() > 1)
        request_for_worker->set_url_list({ request_for_worker->current_url() });
    active_worker->agent->dispatch_service_worker_fetch_event(move(request_for_worker), controller->service_worker_client_id(), controller->service_worker_resulting_client_id(), on_response);
}

}
