/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibFetch/Fetch/Infrastructure/HTTP.h>
#include <LibWeb/Bindings/NavigatorUAData.h>
#include <LibWeb/Bindings/Wrappable.h>

namespace Web::HTML {

class NavigatorUAData;

extern "C" NavigatorUAData* web_html_navigator_user_agent_data(EnvironmentSettingsObject&, NavigatorUAData*);

class NavigatorUAData final : public Bindings::GCAllocatedWrappable {
    WEB_WRAPPABLE(NavigatorUAData, Bindings::GCAllocatedWrappable);
    GC_DECLARE_ALLOCATOR(NavigatorUAData);

public:
    bool uses_user_agent_preset() const { return m_uses_user_agent_preset; }
    String const& user_agent() const { return m_user_agent; }
    void set_user_agent(String user_agent) { m_user_agent = move(user_agent); }
    bool mobile() const { return m_hints.mobile; }
    Utf16String platform() const;
    void get_high_entropy_values(Vector<Utf16String> const&, GC::Ref<WebIDL::Promise>) const;
    Bindings::UALowEntropyJSON to_json() const;

private:
    friend NavigatorUAData* web_html_navigator_user_agent_data(EnvironmentSettingsObject&, NavigatorUAData*);
    NavigatorUAData(EnvironmentSettingsObject&, Fetch::Infrastructure::UserAgentClientHints, bool uses_user_agent_preset);
    bool should_suppress_user_agent_hints() const;
    Vector<Bindings::NavigatorUABrandVersion> brand_versions() const;
    virtual GC::Ptr<Bindings::Wrappable> relevant_global_impl() const override;
    virtual void visit_edges(GC::Cell::Visitor&) override;

    GC::Ref<EnvironmentSettingsObject> m_settings;
    Fetch::Infrastructure::UserAgentClientHints m_hints;
    String m_user_agent;
    bool m_uses_user_agent_preset;
};

}
