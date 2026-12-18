/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/JsonObject.h>
#include <LibFetch/Loader/LoaderConfig.h>
#include <LibGC/Function.h>
#include <LibGC/Heap.h>
#include <LibWeb/DOM/Document.h>
#include <LibWeb/Fetch/Fetching/ClientContextSnapshots.h>
#include <LibWeb/HTML/DedicatedWorkerGlobalScope.h>
#include <LibWeb/HTML/EventLoop/EventLoop.h>
#include <LibWeb/HTML/NavigatorUAData.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/HTML/Scripting/TemporaryExecutionContext.h>
#include <LibWeb/HTML/Window.h>
#include <LibWeb/WebDriver/JSON.h>
#include <LibWeb/WebIDL/Promise.h>
#include <LibWebCommon/Loader/UserAgent.h>

namespace Web::HTML {

extern "C" void web_html_navigator_ua_data_resolve_promise(WebIDL::Promise const&, void const*, void (*)(void const*, void*, WebDriver::JSONNodeSteps));
extern "C" void web_html_navigator_ua_data_brands(NavigatorUAData const&, void*, WebDriver::JSONNodeSteps);

GC_DEFINE_ALLOCATOR(NavigatorUAData);

NavigatorUAData* web_html_navigator_user_agent_data(EnvironmentSettingsObject& settings, NavigatorUAData* previous)
{
    auto loader_config = current_loader_config();
    auto user_agent = Fetch::Fetching::environment_default_user_agent_value(loader_config->config, settings);
    bool uses_user_agent_preset = loader_config->config.user_agent != Web::default_user_agent;
    if (previous && previous->user_agent() == user_agent && previous->uses_user_agent_preset() == uses_user_agent_preset)
        return previous;

    auto data = GC::Heap::the().allocate<NavigatorUAData>(settings, Fetch::Infrastructure::user_agent_client_hints(user_agent.bytes_as_string_view()), uses_user_agent_preset);
    data->set_user_agent(move(user_agent));
    return data.ptr();
}

NavigatorUAData::NavigatorUAData(EnvironmentSettingsObject& settings, Fetch::Infrastructure::UserAgentClientHints hints, bool uses_user_agent_preset)
    : m_settings(settings)
    , m_hints(move(hints))
    , m_uses_user_agent_preset(uses_user_agent_preset)
{
}

GC::Ptr<Bindings::Wrappable> NavigatorUAData::relevant_global_impl() const
{
    return &m_settings->global_object_impl();
}

void NavigatorUAData::visit_edges(GC::Cell::Visitor& visitor)
{
    Base::visit_edges(visitor);
    visitor.visit(m_settings);
}

bool NavigatorUAData::should_suppress_user_agent_hints() const
{
    return m_uses_user_agent_preset || current_loader_config()->config.user_agent != Web::default_user_agent;
}

template<typename T>
static void set_member(JsonObject& result, StringView name, Optional<T> const& value)
{
    if (!value.has_value())
        return;
    if constexpr (IsSame<T, Utf16String>)
        result.set(name, value->to_utf8());
    else
        result.set(name, *value);
}

static JsonArray brand_array(ReadonlySpan<Bindings::NavigatorUABrandVersion> brands)
{
    JsonArray result;
    for (auto const& brand : brands) {
        JsonObject entry;
        set_member(entry, "brand"sv, brand.brand);
        set_member(entry, "version"sv, brand.version);
        result.must_append(move(entry));
    }
    return result;
}

void web_html_navigator_ua_data_brands(NavigatorUAData const& data, void* context, WebDriver::JSONNodeSteps steps)
{
    WebDriver::lend_json_nodes(brand_array(data.to_json().brands->span()), context, steps);
}

Vector<Bindings::NavigatorUABrandVersion> NavigatorUAData::brand_versions() const
{
    Vector<Bindings::NavigatorUABrandVersion> brands;
    if (should_suppress_user_agent_hints())
        return brands;

    for (auto const& brand : m_hints.brands) {
        brands.append({
            .brand = Utf16String::from_utf8(brand.brand),
            .version = Utf16String::from_utf8(brand.version),
        });
    }
    return brands;
}

Utf16String NavigatorUAData::platform() const
{
    return Utf16String::from_utf8(m_hints.platform);
}

static Utf16String architecture()
{
#if ARCH(X86_64) || ARCH(I386)
    return "x86"_utf16;
#elif ARCH(AARCH64)
    return "arm"_utf16;
#else
    return {};
#endif
}

// https://wicg.github.io/ua-client-hints/#getHighEntropyValues
static JsonObject high_entropy_values_object(Bindings::UADataValues const& values)
{
    JsonObject result;
    set_member(result, "architecture"sv, values.architecture);
    set_member(result, "bitness"sv, values.bitness);
    if (values.brands.has_value())
        result.set("brands"sv, brand_array(values.brands->span()));
    if (values.form_factors.has_value()) {
        JsonArray factors;
        for (auto const& value : *values.form_factors)
            factors.must_append(value.to_utf8());
        result.set("formFactors"sv, move(factors));
    }
    if (values.full_version_list.has_value())
        result.set("fullVersionList"sv, brand_array(values.full_version_list->span()));
    set_member(result, "mobile"sv, values.mobile);
    set_member(result, "model"sv, values.model);
    set_member(result, "platform"sv, values.platform);
    set_member(result, "platformVersion"sv, values.platform_version);
    set_member(result, "uaFullVersion"sv, values.ua_full_version);
    set_member(result, "wow64"sv, values.wow64);
    return result;
}

static void resolve_high_entropy_values(WebIDL::Promise const& promise, JsonObject const& result)
{
    web_html_navigator_ua_data_resolve_promise(promise, &result, [](void const* result, void* context, WebDriver::JSONNodeSteps steps) {
        WebDriver::lend_json_nodes(*static_cast<JsonObject const*>(result), context, steps);
    });
}

void NavigatorUAData::get_high_entropy_values(Vector<Utf16String> const& hints, GC::Ref<WebIDL::Promise> promise) const
{
    Bindings::UADataValues values;
    values.brands = brand_versions();
    values.mobile = mobile();
    values.platform = platform();

    auto const& global = m_settings->global_object_impl();
    auto allows_high_entropy_user_agent_values = [&] {
        if (auto const* window = as_if<Window>(global))
            return window->associated_document().is_allowed_to_use_feature(DOM::PolicyControlledFeature::ClientHintsUAHighEntropyValues);
        if (auto const* worker = as_if<DedicatedWorkerGlobalScope>(global))
            return worker->allows_high_entropy_user_agent_values();
        return false;
    };
    if (should_suppress_user_agent_hints() || !allows_high_entropy_user_agent_values()) {
        auto result = high_entropy_values_object(values);
        resolve_high_entropy_values(promise, result);
        return;
    }

    if (hints.contains_slow("architecture"_utf16))
        values.architecture = architecture();
    if (hints.contains_slow("bitness"_utf16))
        values.bitness = sizeof(void*) == 8 ? "64"_utf16 : "32"_utf16;
    if (hints.contains_slow("formFactors"_utf16))
        values.form_factors = Vector<Utf16String> { mobile() ? "Mobile"_utf16 : "Desktop"_utf16 };
    if (hints.contains_slow("fullVersionList"_utf16)) {
        Vector<Bindings::NavigatorUABrandVersion> full_version_list;
        for (auto const& brand : m_hints.brands) {
            full_version_list.append({
                .brand = Utf16String::from_utf8(brand.brand),
                .version = Utf16String::from_utf8(brand.full_version),
            });
        }
        values.full_version_list = move(full_version_list);
    }
    if (hints.contains_slow("model"_utf16))
        values.model = Utf16String {};
    if (hints.contains_slow("platformVersion"_utf16))
        values.platform_version = Utf16String {};
    if (hints.contains_slow("uaFullVersion"_utf16)) {
        values.ua_full_version = Utf16String {};
        for (auto const& brand : m_hints.brands) {
            if (brand.brand == BROWSER_NAME ""sv) {
                values.ua_full_version = Utf16String::from_utf8(brand.full_version);
                break;
            }
        }
    }
    if (hints.contains_slow("wow64"_utf16))
        values.wow64 = false;

    auto result = high_entropy_values_object(values);
    queue_a_task(Task::Source::Permissions, nullptr, nullptr,
        GC::create_function(GC::Heap::the(), GC::captures(promise, result), [](auto& promise, auto& result) {
            TemporaryExecutionContext execution_context { WebIDL::promise_relevant_settings_object(promise), TemporaryExecutionContext::CallbacksEnabled::Yes };
            resolve_high_entropy_values(promise, result);
        }));
}

// https://wicg.github.io/ua-client-hints/#toJSON
Bindings::UALowEntropyJSON NavigatorUAData::to_json() const
{
    return {
        .brands = brand_versions(),
        .mobile = mobile(),
        .platform = platform(),
    };
}

}
