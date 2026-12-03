/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibFetch/Fetch/Infrastructure/HTTP/Requests.h>
#include <LibGC/Ptr.h>
#include <LibWeb/Forward.h>

namespace Web::ServiceWorker {

// https://w3c.github.io/ServiceWorker/#handle-fetch
// Answers the fetch's wait for its service worker once the worker has handled the request.
void handle_fetch(GC::Ref<Fetch::Infrastructure::FetchController>, NonnullRefPtr<Fetch::Infrastructure::Request>);

}
