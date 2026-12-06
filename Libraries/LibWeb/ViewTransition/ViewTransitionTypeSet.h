/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/HashTable.h>
#include <AK/Utf16FlyString.h>
#include <LibWeb/Bindings/Wrappable.h>
#include <LibWeb/Export.h>

namespace Web::ViewTransition {

// https://drafts.csswg.org/css-view-transitions-2/#viewtransitiontypeset
class ViewTransitionTypeSet final : public Bindings::GCAllocatedWrappable {
    WEB_WRAPPABLE(ViewTransitionTypeSet, Bindings::GCAllocatedWrappable);
    GC_DECLARE_ALLOCATOR(ViewTransitionTypeSet);

public:
    [[nodiscard]] static GC::Ref<ViewTransitionTypeSet> create();
    virtual ~ViewTransitionTypeSet() override = default;

    size_t set_size() const { return m_types.size(); }
    OrderedHashTable<Utf16FlyString> const& types() const { return m_types; }
    bool has_type(Utf16FlyString const&) const;
    void add_type(Utf16FlyString const&);
    bool remove_type(Utf16FlyString const&);
    void clear_types();

private:
    ViewTransitionTypeSet() = default;

    OrderedHashTable<Utf16FlyString> m_types;
};

}
