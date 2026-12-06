/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibGC/Forward.h>
#include <LibJS/Forward.h>
#include <LibJS/Runtime/Value.h>
#include <LibWeb/Export.h>
#include <LibWeb/Forward.h>

namespace Web::ViewTransition {

class ViewTransitionTypeSet;

}

namespace Web::Bindings {

WEB_API GC::Ref<JS::Set> setlike_entries(JS::Realm&, WrapperWorld const&, ViewTransition::ViewTransitionTypeSet const&);
WEB_API bool setlike_has(ViewTransition::ViewTransitionTypeSet const&, JS::Value);
WEB_API void setlike_add(ViewTransition::ViewTransitionTypeSet&, JS::Value);
WEB_API bool setlike_remove(ViewTransition::ViewTransitionTypeSet&, JS::Value);
WEB_API void setlike_clear(ViewTransition::ViewTransitionTypeSet&);
WEB_API void setlike_on_set_modified_from_js(ViewTransition::ViewTransitionTypeSet&);

}
