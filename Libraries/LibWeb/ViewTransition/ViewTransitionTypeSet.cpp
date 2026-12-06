/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibGC/CellAllocator.h>
#include <LibGC/Heap.h>
#include <LibJS/Runtime/PrimitiveString.h>
#include <LibJS/Runtime/Set.h>
#include <LibWeb/Bindings/WrapperWorld.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/ViewTransition/BindingsGlue.h>
#include <LibWeb/ViewTransition/ViewTransitionTypeSet.h>

namespace Web::ViewTransition {

GC_DEFINE_ALLOCATOR(ViewTransitionTypeSet);

GC::Ref<ViewTransitionTypeSet> ViewTransitionTypeSet::create()
{
    return GC::Heap::the().allocate<ViewTransitionTypeSet>();
}

bool ViewTransitionTypeSet::has_type(Utf16FlyString const& type) const
{
    return m_types.contains(type);
}

void ViewTransitionTypeSet::add_type(Utf16FlyString const& type)
{
    m_types.set(type, AK::HashSetExistingEntryBehavior::Keep);
}

bool ViewTransitionTypeSet::remove_type(Utf16FlyString const& type)
{
    return m_types.remove(type);
}

void ViewTransitionTypeSet::clear_types()
{
    m_types.clear();
}

}

namespace Web::Bindings {

static WrapperWorldWeakValueCacheMap<ViewTransition::ViewTransitionTypeSet const, JS::Set>& view_transition_type_set_caches()
{
    static NeverDestroyed<WrapperWorldWeakValueCacheMap<ViewTransition::ViewTransitionTypeSet const, JS::Set>> caches;
    return *caches;
}

static WrapperWorldWeakValueCache<JS::Set>& view_transition_type_set_cache_for(ViewTransition::ViewTransitionTypeSet const& type_set)
{
    return view_transition_type_set_caches().cache_for(type_set);
}

static Utf16FlyString type_from_set_value(JS::Value value)
{
    VERIFY(value.is_string());
    return Utf16FlyString::from_utf16(value.as_string().utf16_string_view());
}

static void add_type_to_set(JS::Set& set_entries, Utf16FlyString const& type)
{
    auto& realm = HTML::relevant_realm(set_entries);
    auto value = GC::make_root(JS::PrimitiveString::create(realm.vm(), type));
    set_entries.set_add(JS::Value { value.ptr() });
}

static void remove_type_from_set(JS::Set& set_entries, Utf16FlyString const& type)
{
    auto& realm = HTML::relevant_realm(set_entries);
    auto value = GC::make_root(JS::PrimitiveString::create(realm.vm(), type));
    set_entries.set_remove(JS::Value { value.ptr() });
}

static GC::Root<JS::Set> create_set_entries(JS::Realm& realm, OrderedHashTable<Utf16FlyString> const& types)
{
    auto set_entries = GC::make_root(JS::Set::create(realm));
    for (auto const& type : types)
        add_type_to_set(*set_entries, type);
    return set_entries;
}

GC::Ref<JS::Set> setlike_entries(JS::Realm& realm, WrapperWorld const& wrapper_world, ViewTransition::ViewTransitionTypeSet const& type_set)
{
    auto& cache = view_transition_type_set_cache_for(type_set);
    if (auto set_entries = cache.get(wrapper_world))
        return *set_entries;

    auto set_entries = create_set_entries(realm, type_set.types());
    cache.set(wrapper_world, set_entries.ptr());
    return GC::Ref { *set_entries };
}

bool setlike_has(ViewTransition::ViewTransitionTypeSet const& type_set, JS::Value value)
{
    return type_set.has_type(type_from_set_value(value));
}

void setlike_add(ViewTransition::ViewTransitionTypeSet& type_set, JS::Value value)
{
    auto type = type_from_set_value(value);
    type_set.add_type(type);
    view_transition_type_set_cache_for(type_set).for_each([&](auto& set_entries) {
        add_type_to_set(set_entries, type);
    });
}

bool setlike_remove(ViewTransition::ViewTransitionTypeSet& type_set, JS::Value value)
{
    auto type = type_from_set_value(value);
    auto removed = type_set.remove_type(type);
    if (removed) {
        view_transition_type_set_cache_for(type_set).for_each([&](auto& set_entries) {
            remove_type_from_set(set_entries, type);
        });
    }
    return removed;
}

void setlike_clear(ViewTransition::ViewTransitionTypeSet& type_set)
{
    type_set.clear_types();
    view_transition_type_set_cache_for(type_set).for_each([&](auto& set_entries) {
        set_entries.set_clear();
    });
}

void setlike_on_set_modified_from_js(ViewTransition::ViewTransitionTypeSet&)
{
}

}
