/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/AtomicRefCounted.h>
#include <AK/Mutex.h>
#include <AK/NonnullRefPtr.h>
#include <AK/Optional.h>
#include <LibCore/Forward.h>
#include <LibGC/HoldsNoCellEdges.h>
#include <LibWeb/Export.h>
#include <LibWeb/Forward.h>
#include <LibWebCommon/HTML/SerializationRecords.h>

namespace Web::ServiceWorker {

class WEB_API FetchEventAbortSignal final : public AtomicRefCounted<FetchEventAbortSignal> {
public:
    GC_HOLDS_NO_CELL_EDGES;

    FetchEventAbortSignal();
    ~FetchEventAbortSignal();

    void abort(Optional<HTML::IPCSerializationRecord> const&);
    void follow(DOM::AbortSignal&, ServiceWorkerGlobalScope&);

private:
    using SerializedReason = Optional<IPC::MessageDataType>;

    struct Target {
        NonnullRefPtr<Core::WeakEventLoopReference> loop;
        u64 token;

        void post_abort(SerializedReason);
    };

    Mutex m_mutex;
    bool m_aborted { false };
    SerializedReason m_reason;
    Optional<Target> m_target;
};

void clear_fetch_event_abort_signals();

}
