/*
 * Copyright (c) 2024, Andrew Kaster <andrew@ladybird.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/Optional.h>
#include <AK/RefCounted.h>
#include <AK/Time.h>
#include <AK/Traits.h>
#include <AK/Vector.h>
#include <AK/Weakable.h>
#include <LibGC/Weak.h>
#include <LibURL/URL.h>
#include <LibWeb/Bindings/ServiceWorkerRegistration.h>
#include <LibWeb/Forward.h>
#include <LibWeb/ServiceWorker/NavigationPreloadSettings.h>
#include <LibWeb/ServiceWorker/ServiceWorkerRecord.h>
#include <LibWeb/StorageAPI/StorageKey.h>

namespace Web::ServiceWorker {

// https://w3c.github.io/ServiceWorker/#dfn-service-worker-registration
// This class corresponds to "service worker registration", not "ServiceWorkerRegistration"
// FIXME: This object needs to live at the user-agent level, in LibWebView, not in LibWeb
//        .. And it will need some way to synchronize updates to each 'client' (aka process aka ESO)
class Registration : public RefCounted<Registration>
    , public Weakable<Registration> {
public:
    static void forget_registrations_of_this_agent();

    // https://w3c.github.io/ServiceWorker/#get-registration-algorithm
    static Optional<Registration&> get(StorageAPI::StorageKey const&, Optional<URL::URL> scope);
    static bool is_current(Registration const&);

    // https://w3c.github.io/ServiceWorker/#set-registration-algorithm
    static Registration& set(StorageAPI::StorageKey const&, URL::URL const&, ServiceWorkerUpdateViaCache);

    // https://w3c.github.io/ServiceWorker/#scope-match-algorithm
    static WEB_API Optional<Registration&> match(StorageAPI::StorageKey const&, URL::URL const&);

    static Vector<Registration*> for_storage_key(StorageAPI::StorageKey const&);

    static void remove(StorageAPI::StorageKey const&, URL::URL const&);
    void track_for_navigation(Page&);

    StorageAPI::StorageKey const& storage_key() const { return m_storage_key; }
    URL::URL const& scope_url() const { return m_scope_url; }
    ServiceWorkerUpdateViaCache update_via_cache() const { return m_update_via_cache_mode; }
    void set_update_via_cache(ServiceWorkerUpdateViaCache update_via_cache_mode) { m_update_via_cache_mode = update_via_cache_mode; }

    void set_last_update_check_time(MonotonicTime time) { m_last_update_check_time = time; }

    ServiceWorkerRecord* newest_worker() const;
    ServiceWorkerRecord* installing_worker() const { return m_installing_worker.ptr(); }
    void set_installing_worker(RefPtr<ServiceWorkerRecord> worker) { m_installing_worker = move(worker); }
    ServiceWorkerRecord* waiting_worker() const { return m_waiting_worker.ptr(); }
    void set_waiting_worker(RefPtr<ServiceWorkerRecord> worker) { m_waiting_worker = move(worker); }
    ServiceWorkerRecord* active_worker() const { return m_active_worker.ptr(); }
    void set_active_worker(RefPtr<ServiceWorkerRecord> worker)
    {
        m_active_worker = move(worker);
        if (!m_uses_shared_navigation_preload_settings)
            m_navigation_preload_settings->set_has_active_worker(!!m_active_worker);
    }

    bool is_stale() const;
    bool has_clients(HTML::EventLoop&) const;

    NavigationPreloadSettings& navigation_preload_settings() const { return *m_navigation_preload_settings; }
    void share_navigation_preload_settings(NonnullRefPtr<NavigationPreloadSettings> settings)
    {
        m_navigation_preload_settings = move(settings);
        m_uses_shared_navigation_preload_settings = true;
    }

private:
    Registration(StorageAPI::StorageKey, URL::URL, ServiceWorkerUpdateViaCache);

    StorageAPI::StorageKey m_storage_key; // https://w3c.github.io/ServiceWorker/#service-worker-registration-storage-key
    URL::URL m_scope_url;                 // https://w3c.github.io/ServiceWorker/#dfn-scope-url

    // NOTE: These are "service workers", not "ServiceWorker"s - (i.e, not what is exposed over JS)
    RefPtr<ServiceWorkerRecord> m_installing_worker; // https://w3c.github.io/ServiceWorker/#dfn-installing-worker
    RefPtr<ServiceWorkerRecord> m_waiting_worker;    // https://w3c.github.io/ServiceWorker/#dfn-waiting-worker
    RefPtr<ServiceWorkerRecord> m_active_worker;     // https://w3c.github.io/ServiceWorker/#dfn-active-worker

    Optional<MonotonicTime> m_last_update_check_time;                                           // https://w3c.github.io/ServiceWorker/#dfn-last-update-check-time
    ServiceWorkerUpdateViaCache m_update_via_cache_mode = ServiceWorkerUpdateViaCache::Imports; // https://w3c.github.io/ServiceWorker/#dfn-update-via-cache
    // FIXME: A service worker registration has one or more task queues... https://w3c.github.io/ServiceWorker/#dfn-service-worker-registration-task-queue
    NonnullRefPtr<NavigationPreloadSettings> m_navigation_preload_settings { adopt_ref(*new NavigationPreloadSettings) };
    bool m_uses_shared_navigation_preload_settings { false };
    GC::Weak<Page> m_navigation_registration_page;
};

struct RegistrationKey {
    StorageAPI::StorageKey key;
    ByteString serialized_scope_url;

    bool operator==(RegistrationKey const&) const = default;
};

}

namespace AK {

template<>
struct Traits<Web::ServiceWorker::RegistrationKey> : public DefaultTraits<Web::ServiceWorker::RegistrationKey> {
    static unsigned hash(Web::ServiceWorker::RegistrationKey const& key)
    {
        return pair_int_hash(Traits<Web::StorageAPI::StorageKey>::hash(key.key), Traits<ByteString>::hash(key.serialized_scope_url));
    }
};

}
