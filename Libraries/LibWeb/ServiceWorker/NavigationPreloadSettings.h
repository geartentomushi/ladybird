/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/AtomicRefCounted.h>
#include <AK/ByteString.h>
#include <AK/Mutex.h>
#include <LibGC/HoldsNoCellEdges.h>

namespace Web::ServiceWorker {

class NavigationPreloadSettings final : public AtomicRefCounted<NavigationPreloadSettings> {
public:
    GC_HOLDS_NO_CELL_EDGES;

    struct State {
        bool enabled { false };
        ByteString header_value { "true"sv };
    };

    State state() const
    {
        MutexLocker locker(m_mutex);
        return m_state;
    }

    void set_enabled(bool enabled)
    {
        MutexLocker locker(m_mutex);
        m_state.enabled = enabled;
    }

    void set_header_value(ByteString value)
    {
        MutexLocker locker(m_mutex);
        m_state.header_value = move(value);
    }

private:
    mutable Mutex m_mutex;
    State m_state;
};

}
