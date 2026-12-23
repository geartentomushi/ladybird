# Fork Fixes (`geartentomushi/ladybird`)

Plain-language log of every fix merged on this fork on top of upstream `LadybirdBrowser/ladybird`, grouped by category. Each entry explains the issue, why it existed, and what changed.

Status tags:
- **Active** — additive to upstream and kept in the fork.
- **Partially superseded** — upstream covers part of the original fix; the entry lists the remaining fork behavior.
- **Fixed upstream / Superseded** — upstream later landed its own fix or full implementation; our fork-only code was dropped during sync (regression tests kept where useful).

## Linux sync regression fixtures

| Fixtures | Fork fix |
| --- | --- |
| `service-worker-unregister.html` | [#12](https://github.com/geartentomushi/ladybird/pull/12) |
| `service-worker-claim-bypass.html` | [#120](https://github.com/geartentomushi/ladybird/pull/120), building on [#23](https://github.com/geartentomushi/ladybird/pull/23). Keep a hard-reloaded document uncontrolled when the worker calls `clients.claim()`. |
| `service-worker-forwarded-fetch-abort.html` | [#144](https://github.com/geartentomushi/ladybird/pull/144) |
| `service-worker-navigation-registration-on-worker-thread.html` | [#125](https://github.com/geartentomushi/ladybird/pull/125): expect interception before and after terminating the registering worker. Exact upstream and Firefox agree; Chrome does not expose `WorkerNavigator.serviceWorker`. |
| `service-worker-navigation-cancelled-client.html` | [#120](https://github.com/geartentomushi/ladybird/pull/120) and [#125](https://github.com/geartentomushi/ladybird/pull/125): wait for the pending client lookup to complete before releasing the worker's response, so the fixture observes cancellation rather than racing it. |
| `service-worker-post-message-after-reload.html` | [#120](https://github.com/geartentomushi/ladybird/pull/120), building on [#22](https://github.com/geartentomushi/ladybird/pull/22). Explicitly terminate the worker so the reload still exercises stored-script startup now that the worker can outlive its registering document. |
| `service-worker-lifecycle.html` | [#11](https://github.com/geartentomushi/ladybird/pull/11) |
| `service-worker-respond-with-stream.html` | [#129](https://github.com/geartentomushi/ladybird/pull/129) and [#310](https://github.com/geartentomushi/ladybird/pull/310). Restore end-of-body delivery without another consumer read. |
| `anchor-fallback-scroll-order-and-visible-overflow.html` | [#183](https://github.com/geartentomushi/ladybird/pull/183) |
| `content-visibility-auto-svg-group-invalidation.html` | [#97](https://github.com/geartentomushi/ladybird/pull/97), SVG group bounds invalidation (`4935153dc77`). Observe the iframe's initial skip event before load instead of inferring the state from a layout dump, which updates hosted documents. |
| `style-query-inherited-spelling.html`, `if-style-query-source-spelling.html`, `style-query-substituted-whitespace.html` | [#91](https://github.com/geartentomushi/ladybird/pull/91) |
| `offset-path-url-change.html` | [#308](https://github.com/geartentomushi/ladybird/pull/308) |
| `iframe-fixed-background-clip-border-area.html` | [#322](https://github.com/geartentomushi/ladybird/pull/322) |
| `background-clip-border-area-fixed.html` | [#320](https://github.com/geartentomushi/ladybird/pull/320) |
| `mask-image-inline-space-exclude.html`, `mask-image-inline-space-sliced.html` | [#112](https://github.com/geartentomushi/ladybird/pull/112): serve the fixtures over HTTP so CORS-mode mask images can load; the rendering checks are unchanged. |
| `svg-css-image-masks.html` | [#71](https://github.com/geartentomushi/ladybird/pull/71): serve the fixture over HTTP for the same mask-image fetch requirement. |
| `css-mask-inline.html`, `wpt-import/css/css-masking/mask-image/mask-mode-a.html`, `mask-mode-b.html` | Fetch CSS mask images with anonymous CORS: serve the upstream fixtures over HTTP so CORS-mode mask images can load; the rendering checks are unchanged. |
| `inline-abspos-before-block-column-break.html` | Upstream expects a leading abspos box before a column break to stay in the first column. The fork places it with the block in the next column (`box at 160,0`), which matches Chrome. |
| `ruby-display-boxes-lay-out-like-flow-boxes.html` | Takes upstream's legend lines, since standalone legends now follow their display. Keeps the fork's vertical `display: block ruby` line, where the block child is not shifted by ruby leading. |
| `abspos-sideways-lr-text-fractional-offset.html`, `abspos-vertical-text-fractional-offset.html`, `sideways-text-skip-ink-fractional-offset.html` | [#156](https://github.com/geartentomushi/ladybird/pull/156): snap the containing block's inline origin while preserving fractional advances across split runs. |
| `mask-image-backdrop-filter-rounded-clip.html` | [#146](https://github.com/geartentomushi/ladybird/pull/146): restored consistent source-over rounding on the unified Skia backdrop layer. |
| `select-menulist-button-appearance.html` | [#242](https://github.com/geartentomushi/ladybird/pull/242) |
| `nested-svg-width-inherit-animation.html` | [#209](https://github.com/geartentomushi/ladybird/pull/209) |

---

### Fork sync follow-up — Restore navigation on sites that crash in LibJS *(Fixed upstream)*
- **Issue**: CapCut, Chaturbate and Telekom could crash the renderer while running JavaScript after the upstream sync.
- **Fix**: temporary revert of upstream [`5669e9c4c98`](https://github.com/LadybirdBrowser/ladybird/commit/5669e9c4c98e1303f97302e0843eb5c6bbc78789) until upstream fixes it.
- **Verification**: CapCut loaded 8/8 times on the parent commit and crashed 8/8 times on the reverted commit. All three sites loaded 8/8 times on the sync branch with the revert applied.
- **Upstream**: Upstream's later code generation changes up to [`f6960e9147`](https://github.com/LadybirdBrowser/ladybird/commit/f6960e9147e8854754c45e30dfd8567e8ee21cc0) no longer crash on these sites: with upstream's code generation, CapCut, Chaturbate and Telekom each loaded 8/8 times. The revert was dropped in the step 3 sync.

### Fork sync follow-up — Move relatively positioned inline boxes the right way in `vertical-lr` *(Active)*
- **Issue**: In `vertical-lr` text, `getBoundingClientRect()` reported a relatively positioned inline box (and ruby bases inside one) shifted the opposite way from where it was painted.
- **Why it existed**: The inline box rectangles had the offset added before each line was mirrored into place, so the mirroring flipped the offset too.
- **Fix**: Keep the offset apart for vertical text and add it once the rectangle is physical, as text fragments already do. Matches Chrome.

### Fork sync follow-up — Fix ruby regressions from upstream's ruby layout *(Active)*
- **Issue**: After upstream's new ruby layout ([`55ff522b43`](https://github.com/LadybirdBrowser/ladybird/commit/55ff522b43)), 47 WPT tests that passed on the fork failed: text emphasis references drawn with ruby, right-to-left ruby, `ruby-position: alternate under`, line breaking between bases, ruby in multicol and `line-clamp`, and `rt` line spacing.
- **Why it existed**: Upstream's layout misses cases the fork's old ruby code handled: annotations took room in bidi-reordered lines, `rt` kept an inherited `line-height`, the UA sheet gave ruby `unicode-bidi: isolate` (Chrome computes `normal`), soft wraps looked at annotation text, emphasis marks painted from the wrong origin inside annotations, `vertical-align: top`/`bottom` inside ruby aligned to the whole line, a clamped last line borrowed leading from the hidden line after it, annotations overlapped atomic bases by their font's ink inset, and annotations sat on a `line-height: normal` base's glyphs instead of above its line gap.
- **Fix**: Keep annotations out of bidi line room and lay out each column from its bases, add `rtc, rt { line-height: normal }` to the UA sheet and force isolation in layout instead, parse `alternate under`, check soft wraps on base text only, paint annotation emphasis from the annotation's own origin, align `top`/`bottom` atomics to their ruby row, stop a clamped line from sharing leading with hidden lines, keep annotation insets toward text bases only, and keep the line-box leading of a `line-height: normal` base (including fallback fonts' line gaps) between it and its annotations.

### Fork sync follow-up — Keep the baselines of size-contained flex items *(Active)*
- **Issue**: A size-contained multicol flex item no longer took part in baseline alignment, failing `contain-size-multicol-003.html`.
- **Why it existed**: Upstream's flex line sizing ([`748b0f0e59`](https://github.com/LadybirdBrowser/ladybird/commit/748b0f0e59)) skips measuring baselines for any item with a natural block size, and size containment gives one.
- **Fix**: Still measure content baselines for size-contained items, which size as if empty but keep their contents' baselines.

### [PR #300](https://github.com/geartentomushi/ladybird/pull/300) — Give form submissions priority over javascript: URL results *(Active)*
- **Issue**: When a `javascript:` URL submitted a form and returned HTML, the frame could load that HTML before the form response.
- **Why it existed**: Scheduling the form submission canceled queued `javascript:` URLs but missed the one already running.
- **Fix**: Discard the running URL's result when it schedules a form submission targeting the same frame.

### Fork sync follow-up — Give rendering threads more stack for deep layout *(Active)*
- **Issue**: Deep trees can exhaust the 64 MiB rendering-stage stack after the upstream layout merge.
- **Why it existed**: Block layout recurses once per nesting level; the Render thread reaches its stack guard during the existing 8,000-level tests.
- **Fix**: Reserve a 128 MiB stack for rendering-stage threads. The stack is reserved rather than committed, so this increases address-space headroom without preallocating the memory.

### Fork sync follow-up — Keep layout jobs on the rendering stack *(Active)*
- **Issue**: Upstream's caller-thread optimization could run layout writes and reclaimed layout frames on the main thread's 8 MiB stack.
- **Why it existed**: `DocumentHost::run` and frame landing used the caller-thread fast path even for jobs that recurse through the layout tree.
- **Fix**: Force state-writing jobs and reclaimed layout frames through the 128 MiB Render thread while retaining the caller-thread optimization for non-layout state reads.

### Fork sync follow-up — Keep resource timing entries for iframe navigations *(Active)*
- **Issue**: An iframe's resource timing entry could be missing when the response passed the timing-allow check.
- **Why it existed**: Navigation fetches moved to the UI process, which cleared the iframe fallback without reporting an entry to the parent document.
- **Fix**: Keep the fallback until UI-process navigation fetches can report their own resource timing.

### Fork sync follow-up — Blockify legend display before transitions *(Superseded upstream)*
- **Issue**: A standalone legend started a transition from inline to block display when first rendered.
- **Fix**: Blockify the legend's starting and normal display through the same style adjustment, keeping starting-style transitions for other elements.
- **Upstream**: Upstream [`e212002ffb`](https://github.com/LadybirdBrowser/ladybird/commit/e212002ffb) lays out a legend outside a fieldset according to its own display, as the HTML rendering rules and the new `legend-sans-fieldset-display` WPT test expect. Blockifying every legend fails that test, so the fork fix was dropped in the step 4 sync. `css-transitions/starting-style-adjustment.html` fails again, as it does on upstream; Chrome blockifies standalone legends and passes it; Firefox 162 keeps them inline and passes only because it does not transition `display`. The subtest is in the nightly known failures. On wpt.fyi, Firefox passes the new `legend-sans-fieldset-display-ruby` test and Chrome and Safari fail it, so upstream's behavior is kept.

### Fork sync follow-up — Select capture devices by group ID *(Active)*
- **Issue**: Audio and video capture ignored exact and ideal group IDs exposed by device enumeration.
- **Fix**: Select devices by the document's salted group IDs. An unsatisfied exact group rejects with `OverconstrainedError` and identifies `groupId`; an unsatisfied ideal group allows fallback.

### Fork sync follow-up — Scope WebDriver click sequences to one command *(Active)*
- **Issue**: Separate WebDriver actions commands could be combined into a double click.
- **Fix**: Do not persist completed click sequences across commands. A pressed button still retains its count until release.

### Fork sync follow-up — Measure transformed children of scroll containers like painting does *(Active)*
- **Issue**: A transformed child of a scroll container with classic scrollbars got a different scrollable area than painting gave it (`css/motion/offset-path-ray-022.html`).
- **Why it existed**: Upstream's step 4 overflow code takes the container's border box from its padding box, which includes the scrollbar gutter; painting measures from the content box.
- **Fix**: Measure the container's border box from its content box in scrollable-overflow too.

### Fork sync follow-up — Skip SVG animations under failed conditional processing *(Active)*
- **Issue**: An SVG animation inside a group whose `systemLanguage` did not match still changed its target (`svg/animations/conditional-processing-01.html`).
- **Why it existed**: Upstream's step 4 SVG animation rewrite evaluates conditional processing for rendering, but not before running an animation.
- **Fix**: Leave an animation element inactive when its own conditional processing attributes, or an ancestor's, evaluate to false.

### Fork sync follow-up — Keep scrolling fieldsets out of subgrids *(Active)*
- **Issue**: A scrolling fieldset with `grid-template: subgrid` showed scrollbar thumbs for content that fit (`css/css-grid/subgrid/scrollbar-gutter-002.html`, and in grid-lanes, `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/row-scrollbar-gutter-002.tentative.html`).
- **Why it existed**: Upstream's step 4 lets a fieldset's content box share its parent grid's tracks, but does not count that box's scrollbar gutters in the subgrid's extra margins.
- **Fix**: A fieldset whose content box scrolls keeps its own tracks, as before step 4, in both its layout and its parent's track sizing.

### Fork sync follow-up — Keep arriving text nodes in order while writes wait *(Active)*
- **Issue**: sina.com.cn crashed the renderer ("the host mints new text identities in order").
- **Why it existed**: Upstream's step 4 (`e2781addb3`) gives new text nodes their style identities in a single "text arrivals" write. While a rendering update sets queued writes aside, mints stay queued so they keep their order, but the new arrivals write was not counted as a mint. A batch of arrivals waited behind newer ones, and the engine saw identities out of order. Upstream master still has this.
- **Fix**: Count text arrivals as mints, so they stay queued in the order the host made them.

---

## WebCodecs & Video Playback

### Validate the origins and opacity of partial media responses (TASK-208) *(Active)*
- **Issue**: Video could start instead of reporting a load error when a service worker and the network supplied incompatible partial responses.
- **Why it existed**: The media loader checked each byte range in isolation. Fetch also assigned the request URL to synthesized responses, hiding their rewritten origin from media verification.
- **Fix**: Reject partial responses that mix opaque and non-opaque data or combine opaque responses with different origins. Preserve the rewritten origin for media verification without changing Fetch's response filtering or URL handling.

### [PR #345](https://github.com/geartentomushi/ladybird/pull/345) — Accept overlapping partial responses when loading media *(Active)*
- **Issue**: Media could fail to start if a server returned a byte range that started before the requested byte but included it.
- **Why it existed**: Upstream commit `eb64074c826` made media requests always use a range, exposing a check that rejected responses whose start did not match exactly.
- **Fix**: Skip the bytes before the requested offset and use the rest of the response, while still rejecting invalid ranges and responses that do not cover the requested byte.

### [PR #298](https://github.com/geartentomushi/ladybird/pull/298) — End MediaStream playback immediately when the stream becomes inactive *(Active)*
- **Issue**: Removing the last audio track from an audio+video `MediaStream` did not immediately mark `<audio>` elements as `ended` or fire the `ended` event, regressing WPT `/mediacapture-streams/MediaStream-removetrack.https.html`.
- **Why it existed**: Upstream commit `b10626380f8` tied `HTMLMediaElement` MediaStream ended state to `PlaybackManager::state() == Ended`, which waits for `LiveDemuxer::PLAYBACK_DELAY` (~150 ms) before transitioning to `Ended`.
- **Fix**: Restored spec-defined `MediaStream` active/audible ended tracking in `HTMLMediaElement` and `libweb_rust` so `ended` flips and queues immediately when the stream becomes inactive or inaudible, while guarding against a duplicate `ended` event when `PlaybackManager` later finishes draining.

### [PR #25](https://github.com/geartentomushi/ladybird/pull/25) — Add WebCodecs `EncodedVideoChunk` *(Active)*
- **Issue**: Sites using WebCodecs failed immediately because `EncodedVideoChunk` did not exist.
- **Why it existed**: Ladybird had no WebCodecs API implementation yet.
- **Fix**: Added the `EncodedVideoChunk` WebIDL interface and backing C++ type so scripts can construct and copy encoded video packets.

### [PR #26](https://github.com/geartentomushi/ladybird/pull/26) — Add WebCodecs `VideoDecoder` and `VideoFrame` *(Active)*
- **Issue**: Sites decoding video streams in JS (e.g. custom players, editors, conferencing) could not decode chunks or draw decoded frames.
- **Why it existed**: Ladybird lacked the WebCodecs decoding pipeline between `LibWeb` and `MediaServer`.
- **Fix**: Added `VideoDecoder` and `VideoFrame` in `LibWeb`, wired to a dedicated `WebCodecsVideoDecoder` worker thread in `MediaServer`, with canvas/2D draw support.

### [PR #28](https://github.com/geartentomushi/ladybird/pull/28) — Accept `VideoFrame` as a WebGL `TexImageSource` *(Active)*
- **Issue**: WebGL apps that upload decoded WebCodecs frames into textures (`texImage2D` / `texSubImage2D`) threw a type error.
- **Why it existed**: `TexImageSource` only accepted images, canvases, and `<video>` elements, not `VideoFrame`.
- **Fix**: Added `VideoFrame` to WebGL's `TexImageSource` upload path.

### [PR #33](https://github.com/geartentomushi/ladybird/pull/33) — Limit WebCodecs decoders and queued chunk backlog *(Active)*
- **Issue**: A buggy or abusive page could open unbounded `VideoDecoder` threads or queue unbounded encoded chunks in `MediaServer`, exhausting memory.
- **Why it existed**: `MediaServer` accepted every `create_webcodecs_video_decoder` and `decode` IPC without per-client or process-wide caps.
- **Fix**: Added per-client and per-process decoder limits and a queued chunk/byte backlog limit in `LibMediaClient` and `MediaServer`.

### [PR #38](https://github.com/geartentomushi/ladybird/pull/38) — Use CPU-readable decoders for WebCodecs *(Active)*
- **Issue**: On Linux, WebCodecs failed to read back decoded frames when a hardware/Vulkan decoder produced GPU-only dma-buf surfaces.
- **Why it existed**: `VideoDecoderRegistry` selected the highest-priority decoder regardless of whether its output frames could be read back into CPU memory for `VideoFrame` sharing.
- **Fix**: Require readback in WebCodecs capability queries and decoder creation. Skip unreadable registrations and the delegated Linux hardware decoder set while still letting normal media playback use it.

### [PR #15](https://github.com/geartentomushi/ladybird/pull/15) — Preserve VP9 WebM alpha when seeking Media Source frames *(Active)*
- **Issue**: Seeking can lose alpha data when Media Source reconstructs a coded frame to adjust codec configuration.
- **Fix**: Preserve alpha data in the reconstructed frame. Upstream `ff0bad317ff`, `d3b1c993a23`, and `861d7d40908` replace the fork's general VP9 alpha demuxing, decoding, and compositing.

### [PR #7](https://github.com/geartentomushi/ladybird/pull/7) — Finish loading MP4s with empty track handler names *(Active)*
- **Issue**: The empty MP4 track-handler regression fixture no longer finishes loading after the upstream sync, even though upstream `442282c466e` fixes the original demuxer crash.
- **Why it existed**: Upstream `b10626380f8` made the playback manager go directly from Starting to Ended when it encounters end of stream, leaving this on-demand media waiting for data to complete its load event.
- **Fix**: Limit the immediate Starting-to-Ended transition to live playback, preserving on-demand startup behavior without duplicating the upstream demuxer fix.

---

## Service Workers

### [PR #310](https://github.com/geartentomushi/ladybird/pull/310) — Checkpoint microtasks during `FetchEvent` dispatch *(Fixed upstream)*
- **Issue**: After awaiting an already-settled `event.preloadResponse`, a fetch listener could no longer call `waitUntil()` or `respondWith()`.
- **Why it existed**: The fetch setup execution context stayed on the stack during dispatch, preventing listener cleanup from running the microtask checkpoint before dispatch ended.
- **Upstream**: `1b1e4481f90` drops the temporary execution context before dispatching the Rust fetch event, allowing listener cleanup to run the microtask checkpoint during dispatch.

### [PR #165](https://github.com/geartentomushi/ladybird/pull/165) — Restore navigation preload after service worker interception *(Partially superseded)*
- **Issue**: Navigations failed when a service worker tried to respond with its preloaded network response.
- **Why it existed**: [PR #125](https://github.com/geartentomushi/ladybird/pull/125) enabled navigation fetch events while `registration.navigationPreload` and the preloaded response were still unimplemented.
- **Upstream**: `979169364ce` starts navigation preload alongside the fetch event and exposes the streamed response through `event.preloadResponse`.
- **Fix**: Keep the preload alive while the worker's response body can still consume it, and signal navigation cancellation as an `AbortError` before or after preload headers arrive.

### [PR #215](https://github.com/geartentomushi/ladybird/pull/215) — Resolve navigation preload when the chunked body is malformed *(Active)*
- **Issue**: `event.preloadResponse` rejected when the first chunk was malformed, even though the server had already sent valid response headers.
- **Why it existed**: RequestServer normally forwards headers when the first decoded body bytes arrive. If libcurl reported a receive error before producing any bytes, the headers were lost.
- **Fix**: Forward complete final response headers before reporting a receive error, so preload resolves with a response whose body errors when read.

### [PR #158](https://github.com/geartentomushi/ladybird/pull/158) — Enforce Content Security Policy on service worker imports *(Active)*
- **Issue**: A service worker could load a module import the registering page prohibited, and a blocked classic import could fire its violation event before the worker could handle it.
- **Why it existed**: The module update used the worker's response policy in place of the registering page's policy, and synchronous classic imports let other worker tasks run while waiting. Stored imports also skipped the worker's policy checks.
- **Fix**: Apply both policies during module updates, check stored imports against the worker's policy, and keep classic imports synchronous so violation events arrive after the call returns. A change to the entry script's policy can trigger an update even if its bytes are unchanged.
- **Sync follow-up**: Report Resource Timing for synchronous classic imports to the worker even though the fetch uses a parallel queue.
- **Sync follow-up 2**: Upstream checks imported scripts concurrently; each check still uses the entry script's policies and referrer.

### [PR #11](https://github.com/geartentomushi/ladybird/pull/11) — Run service workers through `install` and `activate` *(Fixed upstream)*
- **Issue**: Registering a service worker stopped before executing the worker script's `install` and `activate` lifecycle events.
- **Why it existed**: Service worker registration created metadata without running the worker script or firing `ExtendableEvent` lifecycle transitions.
- **Upstream**: `11abfa728e9` runs installation and activation in the Hub-owned service worker lifecycle.
- **Sync regression coverage**: The [Install algorithm's `installFailed` branch](https://w3c.github.io/ServiceWorker/#installation-algorithm) runs Update Worker State with "redundant", then Update Registration State with "installing" and null. Exact upstream, Chrome 159, and Firefox 162 all report `registration.installing === null` in `service-worker-lifecycle.html`. The fixture still checks the full lifecycle and failed registration lookup.

### [PR #12](https://github.com/geartentomushi/ladybird/pull/12) — Implement `ServiceWorkerRegistration.unregister()` *(Partially superseded)*
- **Issue**: Pages calling `registration.unregister()` got an unimplemented failure or stale registration.
- **Why it existed**: The `unregister()` method was not implemented in `ServiceWorkerRegistration` / `Job`.
- **Upstream**: `11abfa728e9` schedules an unregister job through the Rust registration and Hub.
- **Retained behavior**: Keep an unregistered worker alive through its activation event, then try to clear the unregistered registration once activation finishes (`04005b0ba64`).

### [PR #16](https://github.com/geartentomushi/ladybird/pull/16) — Expose service worker interfaces by default *(Fixed upstream)*
- **Issue**: Sites feature-detecting `'serviceWorker' in navigator` treated Ladybird as lacking service worker support unless a flag was manually enabled.
- **Why it existed**: Service worker APIs were hidden behind an off-by-default experimental flag.
- **Upstream**: `32811aa622c` removes the experimental flag from service worker interfaces.

### [PR #18](https://github.com/geartentomushi/ladybird/pull/18) — Implement `ServiceWorkerGlobalScope.registration` *(Fixed upstream)*
- **Issue**: Service worker scripts accessing `self.registration` received `undefined` or threw.
- **Why it existed**: `ServiceWorkerGlobalScope` did not expose its associated `ServiceWorkerRegistration`.
- **Upstream**: `8ae521375b6` exposes the registration from the Rust service worker global scope.

### [PR #22](https://github.com/geartentomushi/ladybird/pull/22) — Implement `ServiceWorker.postMessage()` *(Fixed upstream)*
- **Issue**: Pages could not send messages to a service worker via `worker.postMessage(...)`.
- **Why it existed**: `ServiceWorker.postMessage()` and `ExtendableMessageEvent` were not implemented.
- **Upstream**: `8ae521375b6` delivers messages between clients and service workers, using `ExtendableMessageEvent` for worker delivery.

### [PR #23](https://github.com/geartentomushi/ladybird/pull/23) — Implement `ServiceWorkerGlobalScope.clients` and `clients.claim()` *(Fixed upstream)*
- **Issue**: Service workers calling `self.clients.claim()` during activation failed, breaking common PWA activation flows.
- **Why it existed**: The `Clients` interface and `claim()` algorithm were missing from `LibWeb/ServiceWorker`.
- **Upstream**: `2100a034daf` adds Rust-backed `Clients`; `979f8023037` implements claiming clients through the Hub.

### Report Resource Timing for service worker responses *(Active; PR pending)*
- **Issue**: Responses from `respondWith()` could report zero body sizes and connection timestamps that did not match `fetchStart`.
- **Why it existed**: The outer fetch did not measure the body returned by the service worker, and Resource Timing returned zero when the outer fetch had no connection.
- **Fix**: Report the bytes delivered by the service worker for both body sizes, keep opaque body sizes at zero, and use the outer fetch's `fetchStart` for its connection timestamps without exposing the worker's network timing.

### [PR #116](https://github.com/geartentomushi/ladybird/pull/116) — Intercept fetches of controlled pages with `FetchEvent` *(Fixed upstream)*
- **Issue**: A service worker could not answer a page's requests (offline pages, cached assets), and `navigator.serviceWorker.controller` was always `null` even on pages the worker controls.
- **Why it existed**: Fetches never went to the service worker; `FetchEvent` and the "handle fetch" step were missing, and pages were never linked to their active worker.
- **Upstream**: `979f8023037` attaches eligible clients to their active worker; `1b1e4481f90` dispatches their subresource fetches and falls back to the network if the worker does not respond.

### [PR #140](https://github.com/geartentomushi/ladybird/pull/140) — Follow redirects returned by service workers *(Fixed upstream)*
- **Issue**: A page following a redirect from a service worker could loop until its fetch failed.
- **Why it existed**: Each redirected request still showed the service worker the original address.
- **Upstream**: `1b1e4481f90` gives the fetch event the current request URL; `5c2dbc56ec8` preserves the earlier hops for policy checks.

### [PR #129](https://github.com/geartentomushi/ladybird/pull/129) — Stream service worker `respondWith()` bodies *(Partially superseded)*
- **Issue**: A page could not read any of a service worker's response until the entire body was ready, so streams that stayed open could make the page hang.
- **Why it existed**: Ladybird buffered the whole body before sending the response to the page.
- **Upstream**: `1b1e4481f90` passes the response body over a separate cancelable stream.
- **Retained fix**: Keep reads pending when the consumer's forwarding queue empties so a late end of body is delivered even if it does not issue another read.

### [PR #134](https://github.com/geartentomushi/ladybird/pull/134) — Send dedicated workers' fetches to the service worker *(Fixed upstream)*
- **Issue**: A `new Worker()` started by a page a service worker controls loaded its script and made its requests straight from the network, so a service worker could not serve or cache them, and `FetchEvent.clientId` was never the worker's.
- **Why it existed**: A dedicated worker runs in its own thread, which does not know the page's service worker registrations, so its fetches skipped the service worker.
- **Upstream**: `1b1e4481f90` dispatches dedicated-worker script and subresource requests to service workers with the appropriate client IDs.

### [PR #119](https://github.com/geartentomushi/ladybird/pull/119) — Retry service worker readiness in navigated iframes *(Active)*
- **Issue**: Reading `navigator.serviceWorker.ready` before an iframe leaves `about:blank` can leave its promise pending after a same-origin navigation into an active worker's scope.
- **Why it existed**: Upstream updates a reused Window's creation URL, but returning a cached ready promise does not retry the registration lookup.
- **Fix**: Re-run the lookup when navigation reuses the initial Window or a worker activates. Pending promises retain their identity, and repeated reads do not queue additional lookups.

### [PR #144](https://github.com/geartentomushi/ladybird/pull/144) — Abort fetches forwarded by service workers *(Partially superseded)*
- **Issue**: A service worker could keep fetching a request that the page had already canceled.
- **Why it existed**: The signal on the request the worker received was not connected to the page's fetch.
- **Upstream**: `1b1e4481f90` sends cancellation and the serialized reason to the worker, which aborts the fetch event's request.
- **Retained behavior**: Forward cancellation to the worker after response headers arrive if its response body is still streaming.

### Honor request abortion in Cache.add() and Cache.addAll() *(Active)*
- **Issue**: Adding a request to a cache could fail with a TypeError if it was already aborted, or hang if it was aborted while receiving the response.
- **Why it existed**: Cache.addAll() kept only the internal request, losing its AbortSignal. Shared cache storage now waits for the full response body before committing, so an abandoned download can leave the cache operation pending.
- **Fix**: Keep the signal through body delivery, reject with AbortError, and stop the batch without storing a partial response.

### [PR #125](https://github.com/geartentomushi/ladybird/pull/125) — Preserve service worker navigation client IDs and CORS filtering *(Partially superseded)*
- **Issue**: A service worker only saw a page's subresource requests. Navigating a page or iframe inside its scope (an offline page, an app shell, a redirect) never reached the worker's `fetch` handler.
- **Why it existed**: The "handle fetch" step was only run for subresource requests. Also, the browser process refused any navigation response that the page's own process produced, because only the network was allowed to produce one.
- **Upstream**: `1b1e4481f90` replaces the fork's renderer-side dispatch with Hub-owned registration matching and response-body delivery. It handles redirects, null response bodies, history-navigation flags, and skips interception for sandboxed-origin iframes and cache-bypassing reloads. `c765de2fad5` also prevents a response sandboxed to an opaque origin from receiving a controller.
- **Superseded behavior**: Navigations no longer exclude registrations made from worker threads. [Handle Fetch](https://w3c.github.io/ServiceWorker/#on-fetch-request-algorithm) matches the navigation's reserved client's storage key and URL to an active registration. [Match Service Worker Registration](https://w3c.github.io/ServiceWorker/#match-service-worker-registration) selects the longest matching scope from the registration map for that key, without considering the registering thread or its lifetime.
- **Retained fix**: When a navigation reuses its initial window, the document adopts the reserved client ID that was given to the worker. This also works when a same-origin redirect leaves the worker's scope.
- **Retained fix**: A navigation uses the requested URL for a service worker's non-redirect response. CORS responses expose only the filtered headers to the document loader; internal CSP still applies, with unexposed policy details redacted in violation events.

### [PR #120](https://github.com/geartentomushi/ladybird/pull/120) — Find and message service worker clients *(Partially superseded)*
- **Issue**: Service workers could not list or look up the pages and workers they serve or reply to a specific client. Clearing site data could leave an unregistered worker running, and changing `updateViaCache` could replace a worker even when its scripts hadn't changed.
- **Why it existed**: Client lookup was missing, and replies always went to the page that registered the worker. Site-data clearing missed workers kept alive after unregistering, and update checks could read older copies of imported scripts from a separate memory cache.
- **Upstream**: `2100a034daf`, `8ae521375b6`, and `979f8023037` implement client lookup, messaging, and controller assignment in the Hub.
- **Retained fix**: The Hub's `clients.claim()` does not claim a document whose navigation used the hard-reload service-worker bypass.
- **Retained fix**: Clear-Site-Data removes controllers and stops the affected registrations' workers, including workers still alive after unregistering. See PR #127.

### [PR #135](https://github.com/geartentomushi/ladybird/pull/135) — Give service workers readable POST bodies *(Fixed upstream)*
- **Issue**: A controlled page's subresource requests with a body, such as a `fetch()` POST, skipped its service worker.
- **Why it existed**: The interception path accepted only requests without a body, because the worker runs on another thread and cannot use the page's stream.
- **Upstream**: `1b1e4481f90` sends reusable request body bytes to the service worker, reconstructs a readable stream there, and retains the original request for network fallback. `9b28d63e28a` additionally handles streamed bodies without a reusable source.

### [PR #151](https://github.com/geartentomushi/ladybird/pull/151) — Give service workers readable POST bodies from dedicated workers *(Fixed upstream)*
- **Issue**: A controlled dedicated worker's subresource requests with a body skipped its service worker.
- **Why it existed**: The dedicated worker could hand only requests without a body to its owner, which knows the service worker.
- **Upstream**: `1b1e4481f90` routes dedicated-worker fetches through the same fetch-event dispatcher and copies reusable body bytes into the request it sends to the service worker.

### [PR #154](https://github.com/geartentomushi/ladybird/pull/154) — Make service workers that opt in with COEP cross-origin isolated *(Active)*
- **Issue**: When a service worker served with `Cross-Origin-Embedder-Policy` tried to `postMessage()` a `SharedArrayBuffer` to a page, it threw `DataCloneError` instead of the page getting a `messageerror` event (a buffer can never be shared between a page and its service worker). A page waiting for that event hung, and WPT `window-serviceworker-failure.https.html` went from OK to TIMEOUT after PR #120 gave service workers a way to reply to a client.
- **Why it existed**: Ladybird only made shared workers cross-origin isolated from their own COEP. Service workers never were, so `self.crossOriginIsolated` was always false and sending a `SharedArrayBuffer` was refused.
- **Fix**: In the upstream service worker process, enable cross-origin isolation when the script opts in with COEP and the registering client's agent cluster is concretely isolated. Retain the client's isolation state with the stored worker so restarts use the same rule. The worker's `SharedArrayBuffer` replies reach the page as a `messageerror`.

---

## HTML Forms & Controls

### Keep vertical number inputs from scrolling the page while typing *(Active; PR pending)*
- **Issue**: Typing a long number into a vertical (`vertical-lr`, `vertical-rl`, `sideways-rl`) number input scrolled the whole page, failing `text-input-vertical-overflow-no-scroll.html`. Chrome and Firefox keep the page still.
- **Why it existed**: The number input's internal text wrapper only allowed itself to shrink horizontally (`min-width: 0`), so in vertical writing modes it grew with the text past the input instead of letting the text scroll inside it. Upstream's newer cursor reveal then scrolled the page to follow the cursor out of the input.
- **Fix**: Use the logical `min-inline-size: 0` so the wrapper stays inside the input in every writing mode, and the input scrolls the text itself.

### [PR #343](https://github.com/geartentomushi/ladybird/pull/343) — Keep selected options inside selectedcontent from copying themselves *(Active)*
- **Issue**: Malformed markup that nested a selected option inside a select's own selectedcontent could duplicate that content and lose a declarative shadow root, failing the selectedcontent strict-dynamic WPT after the upstream sync.
- **Why it existed**: The parser now runs an option's end-of-children steps when the adoption agency algorithm removes it, as the spec requires. Our nearest-ancestor-select lookup still treated an option inside selectedcontent as belonging to the select, so the option copied itself into the selectedcontent that contained it.
- **Fix**: Stop the nearest-ancestor-select lookup and the select's list of options at a selectedcontent element, matching the current HTML spec. Options inside selectedcontent no longer belong to the select, so they are not cloned, counted in `select.options`, or sent with the form. Chrome and Firefox already pass the test.

### [#347](https://github.com/geartentomushi/ladybird/pull/347) — Size date and time fields along their writing mode *(Active)*
- **Issue**: Native date inputs were shorter than they were wide in vertical writing modes.
- **Why it existed**: After upstream made date and time controls fit their fields, the fields' physical height limited their vertical inline size, and the hidden sizing row added columns to their block size.
- **Fix**: Give the fields and hidden sizing row logical block sizes so the date and time fields determine the control's inline size in every writing mode.

### [#348](https://github.com/geartentomushi/ladybird/pull/348) — Center date and time fields when their minimum height applies *(Active)*
- **Issue**: A date input with a minimum height could position its fields and baseline differently from an input with the same explicit height.
- **Why it existed**: After date and time controls began sizing to their fields, their content-based height no longer used the native sizing path that made a clamped height definite before laying out the fields.
- **Fix**: Use the existing form control centering path for date and time inputs so their shadow contents can resolve their percentage height against the clamped size.

### [#329](https://github.com/geartentomushi/ladybird/pull/329) — Respect plaintext direction when measuring text input overflow *(Active)*
- **Issue**: A left-to-right text input with `unicode-bidi: plaintext` reported horizontal overflow for right-to-left text that should not be scrollable.
- **Why it existed**: After the input began measuring its inner scrolling box, that box used the default bidirectional text behavior instead of the setting on the input.
- **Fix**: Pass `unicode-bidi` through the input's internal text wrappers without changing the scrolling box's CSS direction. Inputs with `dir=auto` still scroll in their resolved direction.

### [PR #291](https://github.com/geartentomushi/ladybird/pull/291) — Include classic scrollbar thickness in textarea column sizing *(Active)*
- **Issue**: With classic scrollbars enabled, an auto-sized textarea was narrower than one with a forced scrollbar, even with the same `cols`, in both horizontal and vertical writing modes.
- **Why it existed**: The column-size calculation measured only the characters; generic layout added scrollbar space only when it actually reserved a gutter.
- **Fix**: Include one block-direction scrollbar in the preferred inline size when overflow can show it, without counting already reserved gutters twice. Overlay scrollbars still take no space.

### List box sizing during synchronous layout reads *(Active)*
- **Issue**: Reading the width of a list box immediately after parsing or changing its options could measure the old rows, or just the border of an empty control.
- **Why it existed**: List boxes rebuilt their option rows in a later task, so a synchronous layout read could run before the options were assigned to the control's internal slot.
- **Fix**: Batch pending row updates until style preparation, so layout sees the current options even when a script forces it before the next task.

### Rebuild select controls in their existing shadow root *(Fixed upstream)*
- **Issue**: Changing between a list box and a drop-down could leave options assigned to the discarded shadow tree, misroute their events, or crash on changing back.
- **Why it existed**: Select replaced its entire shadow root rather than removing the old slot and unassigning its options.
- **Upstream**: The fork's early pick `09a5643db08` is superseded by `581d3691feb`. The upstream Rust select implementation retains the shadow root when rebuilding its children, and upstream includes the toggle and garbage-collection tests.

## Layout & Rendering

### Keep sticky intersections and single projected planes crisp *(Active)*
- **Issue**: Two CSS 3D tests drew a strip of the wrong color at an intersection with a sticky box, and a preserve-3d flattening test had too many mismatched edge pixels.
- **Why it existed**: The upstream sync made the compositor draw perspective scenes from separate plane layers, which changed intersection coverage for the sticky boxes and resampled the edges of the isolated projected plane.
- **Fix**: Limit directly rastered planes to their visible bounds for depth sorting, and raster a lone static plane in a projected context directly to avoid resampling its edges.
- **PR**: [#346](https://github.com/geartentomushi/ladybird/pull/346)

### Honor fixed heights on table row groups *(Active)*
- **Issue**: A table section with a fixed height, such as a 20px `<thead>` above a 30px `<tbody>` in a 100px table, did not keep its height: after the upstream sync the header came out 19px and the body 81px, failing table 29 of `css-tables/tentative/table-height-redistribution.html`.
- **Why it existed**: Ladybird ignored the `height` of row groups altogether. The header only came out at 20px before because its text line happened to be 20px tall; the sync made that line 19px, and the table's spare height was handed out by row size, so the body took the leftover.
- **Fix**: A section's fixed height is now a minimum for its rows; inside the section, rows with a percentage height (taken of the section's height) grow first, then rows with no height. The table's spare height then goes to sections without a fixed height; only when every section has one is it split between them by their heights. This matches Chrome on every case tested (20px/80px here); Firefox gives 45px/55px. Percentage section heights and empty fixed-height sections are still ignored.
- **PR**: [#328](https://github.com/geartentomushi/ladybird/pull/328)

### Paint inline parts after a block inside the inline *(Active)*
- **Issue**: When a block sits inside an inline such as a bordered `<span>`, the part of the span after the block could paint underneath the block's text instead of on top of it. Four CSS2 tests (`block-in-inline-empty-001/004`, `emptyspan-1/4`) started failing after the upstream sync, which moved the empty span 1px into the text.
- **Why it existed**: Ladybird painted every line's inline borders and text first, then painted the content of blocks nested inside inlines afterwards. CSS 2 splits the inline around the block, so the parts after the block come after it in painting order ([CSS 2 §9.2.1.1](https://drafts.csswg.org/css2/#anonymous-block-level)).
- **Fix**: Paint the content of a block inside an inline at its own line, between the lines before and after it, and skip it in the later nested-content pass.
- **PR**: [#330](https://github.com/geartentomushi/ladybird/pull/330)

### Paint CSS backgrounds inside the border area *(Active)*
- **Issue**: Background colors and images could not be clipped to the painted border, alone or together with text.
- **Why it existed**: The parser only accepted box and text clips, and painting had no mask for the border's coverage.
- **Fix**: Accept and serialize the new clip in CSSOM and Typed OM, and use the border's geometry without its color transparency to mask each affected layer. When both keywords are present, the mask includes the text too.
- **PR**: [#320](https://github.com/geartentomushi/ladybird/pull/320)

### Keep border-clipped fixed backgrounds stationary during iframe scrolling *(Active)*
- **Issue**: A fixed background clipped to the border area moved with its element when an iframe scrolled without repainting.
- **Why it existed**: The image and its border mask shared a group in the element's coordinate space, so the fixed position was converted using the scroll offset at recording time.
- **Fix**: Keep each fragment's mask in its own box space and record the image in viewport space, so the compositor can position both using the current scroll offset.
- **PR**: [#322](https://github.com/geartentomushi/ladybird/pull/322)

### [PR #325](https://github.com/geartentomushi/ladybird/pull/325) — Grow auto block-size flex columns during fragmentation *(Active)*
- **Issue**: Column-nowrap flexboxes could ignore forced breaks or stop painting while a fragmented auto-sized item still had content.
- **Why it existed**: The column fragmenter advanced the item stream and the container box together, and only handled horizontal writing modes.
- **Fix**: Track the visible box separately from the item stream, respect size limits, and resume column flexboxes in the fragmentainer's writing mode.

### [PR #321](https://github.com/geartentomushi/ladybird/pull/321) — Grow auto block-size flex rows during fragmentation *(Active)*
- **Issue**: Fragmented row flexboxes could ignore forced breaks between rows and stop painting their box before the last fragment of an auto-sized item.
- **Why it existed**: The row fragmenter did not apply breaks between flex lines, and used the unfragmented block size as a cap.
- **Fix**: Resume at forced row breaks and let fragmentation grow auto block sizes, while respecting the container's size limits and continuing to lay out overflow.

### [PR #316](https://github.com/geartentomushi/ladybird/pull/316) — Position absolutely positioned boxes when opposing insets cross *(Active)*
- **Issue**: A box could shrink too far or move to the wrong spot when its opposing insets left less than zero space.
- **Why it existed**: Layout used the negative space to size the box and resolve margins, and aligned the box against edges that had crossed.
- **Fix**: Use zero space before resolving sizes and margins, and move the weaker edge to the stronger edge for placement. The stronger edge follows the containing block's writing mode and direction.

### [PR #317](https://github.com/geartentomushi/ladybird/pull/317) — Align item baselines within reverse-wrapped flex rows *(Partially superseded)*
- **Issue**: In flex rows with `flex-wrap: wrap-reverse`, items using `align-self: baseline` could line up against the wrong side of their flex line.
- **Why it existed**: Line placement and `flex-start` already honored the reversed cross axis, but first-baseline alignment still used the line's usual edge.
- **Fix**: Align each first-baseline group from the line's actual cross-start edge, including in vertical writing modes.
- **Upstream**: [`748b0f0e59`](https://github.com/LadybirdBrowser/ladybird/commit/748b0f0e59) sizes flex lines to their baseline-aligned items and aligns first baselines at the bottom of horizontal wrap-reverse lines.
- **Retained fix**: Upstream still aligns them on the wrong side in `vertical-rl` and `vertical-lr`, so the fork keeps its alignment for vertical writing modes.

### [PR #319](https://github.com/geartentomushi/ladybird/pull/319) — Report SVG geometry sizes in ResizeObserver *(Active)*
- **Issue**: ResizeObserver could report a stroked SVG shape or group as larger than its geometry, and CSS zoom could distort its reported size.
- **Why it existed**: The observer read SVG layout dimensions that include the area covered by the stroke.
- **Fix**: Read the geometric bounding box instead, and apply zoom and device scaling only to the device-pixel size. An outer SVG element still reports the size of its CSS box.

### [PR #318](https://github.com/geartentomushi/ladybird/pull/318) — Update the size of objects displaying mutable SVG documents *(Active)*
- **Issue**: A same-origin SVG document's width, height or viewBox changed, but a synchronous read of its embedding object's dimensions still returned the old size.
- **Why it existed**: The parent only learned the new natural size after laying out the child, and a parent layout read could reuse its previous geometry without doing that.
- **Fix**: Update pending layout for locally embedded SVG documents before reading or laying out their parent, so the existing natural-size handoff can invalidate the container's layout.

### [PR #308](https://github.com/geartentomushi/ladybird/pull/308) — Follow SVG shapes named by `offset-path: url()` *(Active)*
- **Issue**: An element with `offset-path: url(#shape)` sat at the start of its box instead of moving along the referenced SVG path, rect, circle, ellipse, line, polyline or polygon.
- **Why it existed**: The offset-path code had no way to look up the referenced SVG element, so every URL acted like an empty path at the origin.
- **Fix**: Look up the same-document SVG shape and use its geometry as the path. Missing or non-shape targets still use the empty path. When a referenced shape changes, is added or removed, or changes its ID, the elements that use it are placed again.

### [PR #296](https://github.com/geartentomushi/ladybird/pull/296) — Cap classic scrollbar gutters to the used scroller size *(Active)*
- **Issue**: A narrow percentage-sized scroller could grow to the scrollbar's width, and a flex item could leave too little space for a scrollbar.
- **Why it existed**: Layout used the declared width to cap the gutter, without the percentage basis or the size assigned by flex layout.
- **Fix**: Size the gutter with the scroller and carry that same gutter through cached layout and painting. Overlay scrollbars still take no space.

### Reset canvas caps on font assignment
- **Issue**: After upstream added small-caps synthesis, a previous `fontVariantCaps` setting visibly survived assignment of a new canvas font.
- **Fix**: Reset the caps setting on successful `font` assignment, not when re-resolving a font or ignoring an invalid assignment.

### [PR #293](https://github.com/geartentomushi/ladybird/pull/293) — Keep classic viewport scrollbars on the right and bottom in vertical writing modes *(Active)*
- **Issue**: Pages with `writing-mode: vertical-rl` on the root element and classic scrollbars shifted content 15px to the right, breaking orthogonal writing-mode sizing tests (`sizing-orthog-vrl-in-htb-*`).
- **Why it existed**: Classic scrollbar gutter computation and chrome mirroring treated the viewport like a regular element, placing the vertical scrollbar gutter on the physical left in `vertical-rl` instead of keeping it on the physical right.
- **Fix**: Keep the viewport's classic vertical scrollbar on the right and horizontal scrollbar on the bottom across writing modes and directions (matching Chrome and Firefox), while leaving `scrollbar-gutter: both-edges` symmetric and non-viewport scroll containers unchanged.

### [PR #242](https://github.com/geartentomushi/ladybird/pull/242) — Match author-styled dropdowns to `appearance: menulist-button` *(Active)*
- **Issue**: Drop-down selects with `appearance: menulist-button` could still show a rounded native frame, unlike drop-down selects styled with an author background or border.
- **Why it existed**: Painting treated `menulist-button` like `auto` even though HTML defines it to use the drop-down's non-native appearance.
- **Fix**: Paint these drop-downs with their CSS borders and backgrounds, preserving their chevrons and leaving list boxes and other controls unchanged.
- **Upstream**: Upstream now also skips the native style layer for `menulist-button` selects, but for list boxes too. The fork limits that to drop-down selects, since CSS UI says `menulist-button` acts like `auto` on anything else.

### [PR #271](https://github.com/geartentomushi/ladybird/pull/271) — Size and fragment descendant column spanners *(Active)*
- **Issue**: A spanner inside a block in a nested multicol was only one column wide, and the following positioned content could land in the wrong outer column.
- **Why it existed**: The row layout only recognized direct-child spanners and could not resume a spanner's own fragments.
- **Fix**: End the current inner row at the descendant spanner, lay it out across the inner multicol, and resume the row after the spanner even across an outer column break.

### [PR #315](https://github.com/geartentomushi/ladybird/pull/315) — Stop table rows growing past cells whose baseline sits below them *(Active)*
- **Issue**: A table cell whose baseline came from content hanging out below it (for example a size-contained container query box holding a nested table) made its row, and so the cell and table, taller than the cell itself. Nested `table` and `table-cell` query containers in `nested-query-containers.html` came out 1-2px too tall, failing 16 assertions.
- **Why it existed**: When sizing a row, the distance a baseline-aligned cell reaches below the row baseline was never allowed to go negative, so a cell whose baseline was below its bottom edge still stretched the row down to that baseline.
- **Fix**: The row now grows only as far as its baseline-aligned cells' bottom edges actually reach once aligned, which matches Chrome and Firefox. All 32 assertions in the WPT now pass.

### [PR #284](https://github.com/geartentomushi/ladybird/pull/284) — Keep cell spacing out of the row heights of tables without cells *(Active)*
- **Issue**: A table with a fixed height and `border-spacing` but no cells (only empty rows) gave its rows the whole table height, so a 100px table with 10px spacing had a 100px row instead of an 80px one.
- **Why it existed**: PR #241 dropped cell spacing for tables without columns so caption-only tables would not be 2px too big, but that also gave the rows the space the spacing should have taken.
- **Fix**: Rows in such a table now get the table height minus the spacing around and between them, while the table keeps its specified size and never grows because of the spacing, which matches Chrome. Caption-only tables keep the sizes from PR #241.

### [PR #252](https://github.com/geartentomushi/ladybird/pull/252) — Paint collapsed table borders on the correct axes in vertical writing modes *(Active)*
- **Issue**: In vertical tables, collapsed borders could run along the wrong cell edges or outside the table.
- **Why it existed**: Layout resolved the borders in the table's writing mode, but painting treated the resulting grid as horizontal.
- **Fix**: Convert the border grid and its offsets to physical coordinates before painting.

### [PR #241](https://github.com/geartentomushi/ladybird/pull/241) — Include table captions in table size measurements *(Active)*
- **Issue**: For a table with a caption, scripts reading `clientWidth`/`clientHeight` or `scrollWidth`/`scrollHeight` got the size of the table grid alone, without the caption. A table that holds only a caption also came out 2px too big in every measurement, including `offsetWidth`/`offsetHeight`.
- **Why it existed**: Those properties measured the inner table box instead of the outer box that holds both the table and its captions (the box `offsetWidth` already used). Separately, table layout added the gap between cells (`border-spacing`) even when the table had no columns.
- **Fix**: Measure the outer table box for client and scroll sizes too, and lay out a table with no columns (such as one holding only a caption) without any cell spacing, as the CSS Tables spec says. Chrome and Firefox give the same caption-table sizes. A table with columns but no rows still gets the spacing; Chrome and Firefox disagree on that case.

### [PR #234](https://github.com/geartentomushi/ladybird/pull/234) — Keep scroll dimensions of layout-contained boxes *(Active)*
- **Issue**: A layout-contained box could report zero scroll width or height even when a child extended thousands of pixels in that direction.
- **Why it existed**: Ladybird counted some child extents only when scrolling was enabled, so changing the box's overflow setting could change its reported dimensions.
- **Fix**: Count those extents when measuring the contained box itself, without letting them enlarge an ancestor's scrolling area.

### [PR #229](https://github.com/geartentomushi/ladybird/pull/229) — Fix `text-overflow` markers in vertical writing modes *(Active)*
- **Issue**: In vertical writing modes (`vertical-rl`, `vertical-lr`, `sideways-*`), blocks clipping along the inline axis (`overflow-y: clip` with `overflow-x: visible`) did not ellipsize while blocks clipping only `overflow-x` did; upright vertical text (`text-orientation: upright`) drew a sideways ellipsis that could overlap narrow kept letters.
- **Why it existed**: `text-overflow` checked physical `overflow-x` instead of the logical inline-axis overflow, always created ellipsis markers with `is_upright: false`, and trimmed upright glyph clusters using horizontal glyph advances instead of their 1em upright vertical advance.
- **Fix**: Check `overflow-y` in vertical writing modes, shape and position upright ellipsis markers using the existing upright-text path, and measure kept upright clusters using their 1em upright advance.

### [PR #232](https://github.com/geartentomushi/ladybird/pull/232) — Paint explicit SVG text rotation *(Active)*
- **Issue**: SVG text ignored the `rotate` attribute when painted.
- **Why it existed**: The renderer positioned glyphs but did not apply their resolved rotation.
- **Fix**: Rotate each typographic character about its origin, adding the explicit angle to the path direction for text on a path.

### [PR #238](https://github.com/geartentomushi/ladybird/pull/238) — Lay out vertical SVG text *(Active)*
- **Issue**: SVG text with a vertical or sideways writing mode still advanced horizontally.
- **Why it existed**: SVG reported the character orientation but positioned its glyphs on a horizontal baseline.
- **Fix**: Position and size text along the inline axis, paint upright or sideways glyphs as appropriate, and publish the resulting character geometry to the SVG DOM methods.

### [PR #219](https://github.com/geartentomushi/ladybird/pull/219) — Keep text-input block size across writing modes *(Active)*
- **Issue**: Primitive text inputs (`text`, `email`, `password`, `search`, `tel`, `url`, `number`) were 4px too wide in vertical and sideways writing modes compared to their horizontal height.
- **Why it existed**: The default stylesheet used physical `padding: 1px 3px`, which left 3px of padding on the left and right edges (the block axis) in vertical writing modes instead of 1px.
- **Fix**: Switched the default text-input rule to logical `padding-block: 1px; padding-inline: 3px;` so block-axis padding stays 1px in every writing mode.

### [PR #237](https://github.com/geartentomushi/ladybird/pull/237) — Place and paint SVG path markers *(Partially superseded)*
- **Issue**: `<marker>` elements referenced by `marker-start`, `marker-mid` and `marker-end` on paths, lines, polylines and polygons were never drawn, so arrowheads and dots on charts and diagrams were missing.
- **Why it existed**: The marker properties reached computed style ([PR #230](https://github.com/geartentomushi/ladybird/pull/230)), but layout built no boxes for referenced markers and painting never placed them at the shape's vertices.
- **Fix**: Cherry-picked the placement and painting commits of upstream's unmerged [LadybirdBrowser/ladybird#16396](https://github.com/LadybirdBrowser/ladybird/pull/16396) (and the upstream fix it relies on for resource-content percentages), keeping their authorship: markers are laid out as SVG resources, sized from `markerWidth`/`markerHeight`/`markerUnits`, fitted with `viewBox`, positioned by `refX`/`refY`, rotated by `orient` (angles, `auto`, `auto-start-reverse` along lines, Béziers and arcs), clipped to their viewport and repainted when the marker or its target changes. Adapted to the fork's local mask layers and recorder.
- **Upstream**: The marker PR landed upstream, including [`61af3529f8`](https://github.com/LadybirdBrowser/ladybird/commit/61af3529f8) (marker boxes), [`7fc5aaee89`](https://github.com/LadybirdBrowser/ladybird/commit/7fc5aaee89) (painting at path endpoints) and [`c80f4393ed`](https://github.com/LadybirdBrowser/ladybird/commit/c80f4393ed) (viewport clipping). The fork now uses upstream's placement, sizing, orientation and viewport clipping.
- **Retained fix**: The fork keeps markers working with its local mask layers and caps how many times markers nested inside marker content are built and painted.

### [PR #274](https://github.com/geartentomushi/ladybird/pull/274) — Keep SVG markers visible with classic scrollbars *(Active)*
- **Issue**: SVG markers with `overflow="scroll"` could nearly disappear when classic scrollbars were enabled, as in WPT `marker-005`.
- **Why it existed**: Layout reserved scrollbar space inside the marker, shrinking the viewport used to clip its contents.
- **Fix**: Do not reserve scrollbar space for an SVG marker. Its contents still clip to the full marker viewport.

### Paint SVG markers with the referencing shape's fill and stroke *(Active)*
- **Issue**: Marker contents using `context-fill` or `context-stroke` did not pick up the referencing shape's paint.
- **Why it existed**: The paint parser rejected both keywords, and marker recording carried no context paint.
- **Fix**: Resolve the keywords per marker placement or `<use>` instance. Markers use the referencing shape's resolved colors, while `<use>` instances resolve `currentColor` in the instance tree. Gradients and patterns use the context element's coordinate system.

### [PR #276](https://github.com/geartentomushi/ladybird/pull/276) — Share SVG pattern tiles in the display list *(Active)*
- **Issue**: A page drawing many shapes with one SVG pattern could use far more memory than the pattern itself needed.
- **Why it existed**: Display-list fill and stroke commands each copied the entire recorded pattern tile, even when they all drew the same tile.
- **Fix**: Store each shared tile once in the display list and keep it available to reused chunks and embedded SVG images. Fill and stroke commands reference it by ID.

### [PR #221](https://github.com/geartentomushi/ladybird/pull/221) — Report SVG text character rotation *(Active)*
- **Issue**: Scripts could not call `getRotationOfChar()` on SVG text.
- **Why it existed**: SVG text layout did not publish rotation with the character cells used by the DOM text APIs.
- **Fix**: Return each character's rotation in degrees, accounting for writing mode, text orientation, the `rotate` list, and the direction of a text path.

### [PR #224](https://github.com/geartentomushi/ladybird/pull/224) — Hide forms that are direct children of table structure *(Active)*
- **Issue**: Forms directly inside a table, table section, or row rendered as blocks.
- **Why it existed**: The default stylesheet was missing the HTML rendering rule for those forms.
- **Fix**: Apply the [HTML tables rule](https://html.spec.whatwg.org/multipage/rendering.html#tables-2) only in HTML documents, so the listed direct children are hidden even if the page declares an important display value. XHTML documents keep their previous behavior.

### [PR #245](https://github.com/geartentomushi/ladybird/pull/245) — Honor the legacy table `rules` attribute *(Active)*
- **Issue**: Tables with `rules` did not draw the requested lines between rows, columns, cells, or groups.
- **Why it existed**: The attribute set border colors but did not select collapsed borders or give lines to the correct table parts.
- **Fix**: Apply the HTML presentational hints to the table and its matching rows, cells, and groups, while preserving explicit page styles and the outer border from the `border` attribute.

### Render CSS text-overflow strings *(Active; PR pending)*
- **Issue**: Clipped text showed no author-supplied overflow marker.
- **Why it existed**: Inline layout only drew the built-in ellipsis.
- **Fix**: Shape and place the string at the overflowing edge, and clip to whole characters for an empty marker.

### [PR #249](https://github.com/geartentomushi/ladybird/pull/249) — Accumulate SVG motion paths across repeats *(Active; partly superseded upstream)*
- **Issue**: SVG objects with cumulative motion jumped back to the original path on every repeat.
- **Why it existed**: The browser sampled the position within one repeat, without adding the offsets from completed repeats or honoring the total repeat duration.
- **Fix**: Add the path endpoint once per completed repeat, leave the angle unchanged by accumulation, and stop repeating at the specified duration.
- **Upstream**: Upstream `4b28f1cd32` now adds the endpoint once per completed repeat for every `accumulate="sum"` animation, motion paths included, so the fork's own path accumulation was removed in the step 4 sync. The fork keeps stopping at the specified repeat duration.

### Split absolute descendants owned by a nested multicol container *(Active; PR pending)*
- **Issue**: An absolutely positioned box whose containing block was an inner multicol container could overflow one outer column instead of splitting across outer columns.
- **Why it existed**: The inner multicol was not registered as a containing block with the outer columns' absolute positioning pass.
- **Fix**: Register eligible nested multicol containing blocks with the outer columns, and let that pass size and fragment the boxes owned by the inner multicol.

### Resume in-flow nested multicol containers in outer columns *(Active; PR pending)*
- **Issue**: A nested multicol container could overflow one outer column rather than continuing in the next.
- **Why it existed**: Its independent block formatting context laid out all inner columns in a single run.
- **Fix**: Lay out the inner columns that fit in one outer fragmentainer and keep the next inner column's break token in the outer break token.

### Continue positioned descendants in nested columns *(Active; PR pending)*
- **Issue**: An independently positioned descendant in a nested multicol could keep its positioned ancestor from splitting across the outer columns.
- **Why it existed**: The ancestor's column continuation could not route a descendant positioned against a different containing block in the nested multicol.
- **Fix**: Let eligible independent descendants fragment in their own column sequence, carrying pending placement and continuation state to the next outer slice with their containing block. Anchor-dependent chains keep the existing fallback.

### [PR #209](https://github.com/geartentomushi/ladybird/pull/209) — Size animated nested SVG viewports from XML attributes *(Active)*
- **Issue**: A nested SVG could grow to the outer SVG's width when CSS animated its width to `inherit`.
- **Why it existed**: Nested viewports used the same computed CSS sizing properties as outer SVG boxes, so CSS could override the XML dimensions.
- **Fix**: Size nested viewports independently from their width and height attributes, including when an SVG animation changes either attribute.

### [PR #212](https://github.com/geartentomushi/ladybird/pull/212) — Keep resizers visible in WebDriver screenshots *(Active)*
- **Issue**: Adding `will-change: transform` to a resizable box could hide its resize grip in a screenshot.
- **Why it existed**: A box that formed a stacking context skipped its overlay paint phase when the capture disabled overlays, even if that phase drew the box's resize grip.
- **Fix**: Keep the box overlay phase for stacking contexts with resize grips, even when viewport overlays are disabled.

### [PR #197](https://github.com/geartentomushi/ladybird/pull/197) — Continue nested absolutely positioned boxes across columns *(Active)*
- **Issue**: An absolutely positioned box inside another absolutely positioned box could stay in one column instead of continuing across the columns.
- **Why it existed**: The inner box was laid out separately even when the box it was positioned against had already joined the column layout.
- **Fix**: Hand eligible inner boxes to the same column layout, including any extra columns their continuations need.

### [PR #189](https://github.com/geartentomushi/ladybird/pull/189) — Restore the build after merging column fragmentation changes *(Active)*
- **Issue**: The fork stopped building after two multicolumn layout changes were merged.
- **Why it existed**: The code that creates space for a continuing flex child did not initialize the new field for collecting absolutely positioned boxes in a column.
- **Fix**: Leave the field empty for the flex child. The outer column keeps its own collector and receives any pending boxes that belong to it.

### [PR #176](https://github.com/geartentomushi/ladybird/pull/176) — Honor RTL inline-start insets on overconstrained absolute boxes *(Active)*
- **Issue**: Absolutely positioned boxes with fixed opposing insets could start from the wrong edge in RTL containing blocks.
- **Why it existed**: Placement always used the frame-start inset, even when the containing block's inline start was on the opposite side.
- **Fix**: Anchor normal-aligned overconstrained boxes to the containing block's inline-start inset without changing their CSSOM resolved insets.

### [PR #201](https://github.com/geartentomushi/ladybird/pull/201) — Reserve classic scrollbar gutters on the viewport *(Active)*
- **Issue**: A root element's `scrollbar-gutter` did not reserve space in the viewport.
- **Why it existed**: Only classic element scrollports reserved layout space.
- **Fix**: Apply the root's gutter to the viewport, size the initial containing block inside it, and exclude only actual scrollbars from the viewport's CSSOM client dimensions.

### [PR #294](https://github.com/geartentomushi/ladybird/pull/294) — Center modal dialogs above classic scrollbars *(Active)*
- **Issue**: A modal dialog was too low when a classic horizontal scrollbar took up space in the viewport.
- **Why it existed**: Fixed top-layer boxes ignored all viewport gutters, including space occupied by a scrollbar.
- **Fix**: Exclude space occupied by a classic scrollbar from fixed top-layer placement while keeping empty gutters unchanged.

### [PR #200](https://github.com/geartentomushi/ladybird/pull/200) — Relayout after scrollbar gutter changes *(Active)*
- **Issue**: Changing `scrollbar-gutter` or `scrollbar-width` could leave classic scrollports at their old sizes.
- **Why it existed**: Style invalidation did not treat either property as a layout change.
- **Fix**: Relayout after either property changes so descendants use the updated scrollport.

### [PR #199](https://github.com/geartentomushi/ladybird/pull/199) — Reserve element gutters in classic scrollbar mode *(Active)*
- **Issue**: Classic-scrollbar WPTs expected room for scrollbars, but Ladybird used overlay layout in every run.
- **Why it existed**: Overlay scrollbars do not take layout space, even with `scrollbar-gutter: stable`.
- **Fix**: Opt WPT into classic scrollbar layout and reserve element gutters for forced scrollbars, actual overflow, and stable gutters. Normal browsing still defaults to overlay layout.
- **Sync follow-up**: Exclude classic scrollbar gutters from the CSS padding subtracted during pointer resizing, so a content-box element follows the full drag distance.
- **WPT note**: Four Scroll Snap Events scrollbar-drag subtests previously returned early without testing the event API. Classic layout reaches the unsupported event-handler check before any drag; these are not scrollbar-drag regressions. Chrome stable passes all four, and Firefox stable fails all four at the same API check.

### [PR #171](https://github.com/geartentomushi/ladybird/pull/171) — Capture the whole viewport in WebDriver screenshots *(Active)*
- **Issue**: WebDriver screenshots cropped pages whose vertical root started inside the viewport, causing false mismatches in absolute-positioning reftests.
- **Why it existed**: The screenshot started at the document element's box rather than the viewport origin.
- **Fix**: Capture the whole viewport for page screenshots; keep element screenshots anchored to the requested element.

### [PR #177](https://github.com/geartentomushi/ladybird/pull/177) — Keep visible content in place across relayout *(Active)*
- **Issue**: Resizing or removing content above the visible area moved what the user was reading or editing.
- **Why it existed**: Layout only clamped the previous scroll offset to the new scroll range; it did not track how visible content moved.
- **Fix**: Measure a visible anchor before relayout and use its movement to adjust the document or element's scroll position.

### [PR #169](https://github.com/geartentomushi/ladybird/pull/169) — Continue absolutely positioned boxes across columns *(Active)*
- **Issue**: An absolutely positioned box inside a fragmented containing block could be drawn entirely in one column, even when it crossed a column boundary.
- **Why it existed**: The multicolumn layout collected positioned boxes from its columns, but laid each box out only once after laying out the columns.
- **Fix**: Resolve the box's position against its containing block before fragmentation, then lay out and place its continuation in each column it occupies.

### [PR #205](https://github.com/geartentomushi/ladybird/pull/205) — Clone decorations on positioned boxes across columns *(Active)*
- **Issue**: An absolutely positioned box with `box-decoration-break: clone` lost its border and padding at column breaks, and background images were sliced.
- **Why it existed**: The layout and painting code treated each break as a slice even when the box asked for cloned decorations.
- **Fix**: Leave room for the border and padding in each column and draw the decorations separately for each fragment.

### Place positioned boxes in columns when their containing block is transformed *(Active; PR pending)*
- **Issue**: A fixed or absolutely positioned box could appear in the wrong column when an in-flow transformed ancestor established its containing block.
- **Why it existed**: Column layout collected relatively positioned containing blocks but missed static transformed ones, and excluded fixed boxes even when their containing block was local.
- **Fix**: Collect in-flow blocks that establish a fixed-position containing block and use the existing column continuation pass for boxes positioned against them.

### Continue fixed boxes through a transformed flow-root in multicol *(Active; PR pending)*
- **Issue**: A fixed-position descendant of a transformed `display: flow-root` did not continue into the next column.
- **Why it existed**: Independent block formatting contexts were laid out outside the column flow and were not registered as column containing blocks.
- **Fix**: Fragment eligible transformed flow-roots in their own block formatting context and pass their positioned descendants to the existing column continuation pass.

### Keep nested positioned boxes in the same column flow *(Active; PR pending)*
- **Issue**: A positioned descendant of another positioned box could paint in the wrong column when a transform established its containing block.
- **Why it existed**: The column continuation pass did not collect descendants of the positioned fragments it placed.
- **Fix**: Return eligible descendants to that pass with their static positions translated into the current column.

### [PR #187](https://github.com/geartentomushi/ladybird/pull/187) — Respect scroll padding when choosing a scroll anchor *(Active)*
- **Issue**: Content below a toolbar could jump when content behind the toolbar changed size.
- **Why it existed**: Scroll anchoring searched the entire scrollport, even when scroll padding marked part of it as outside the viewing region.
- **Fix**: Choose the anchor within the scroll-padding-adjusted viewing region, even when scroll snapping is disabled.

### Preserve smooth scrolls across scroll anchor adjustments *(Active; PR pending)*
- **Issue**: Hovering a fragment link could change its height and stop the smooth scroll before it reached its destination.
- **Why it existed**: A scroll anchor adjustment sent an instant scroll to the same scroller, replacing the active animation.
- **Fix**: Ignore anchor adjustments while their scroller has an ongoing smooth scroll.

### [PR #194](https://github.com/geartentomushi/ladybird/pull/194) — Preserve a relative scroll after an anchor adjustment *(Active)*
- **Issue**: A page could lose a scripted `scrollBy()` after a same-frame scroll anchor adjustment.
- **Why it existed**: The compositor used the new scroller's final offset from the frame, but then replaced it with the preceding adjustment.
- **Fix**: Keep the frame's final offset when it already includes both a jump and a subsequent relative scroll.
- **Sync follow-up**: Flush anchor adjustments queued by fallback layout before returning client rects; otherwise the caller can compute a relative scroll from geometry measured before the adjustment.

### [PR #188](https://github.com/geartentomushi/ladybird/pull/188) — Keep visible positioned content anchored in multicolumn layout *(Active)*
- **Issue**: Visible text inside an absolutely positioned box in a multicolumn layout could jump when content above it grew.
- **Why it existed**: Anchor selection skipped ancestors whose own box was offscreen, even when their scrollable overflow reached the viewport.
- **Fix**: Use the scrollable overflow when measuring anchor candidates, so the search can reach visible positioned descendants.

### [PR #192](https://github.com/geartentomushi/ladybird/pull/192) — Keep visible content anchored through nested overflow boxes *(Active)*
- **Issue**: Content could jump inside a scrolled panel when a nested overflow box gained content.
- **Why it existed**: The outer panel stopped searching for an anchor at every nested scroll container, even when its contents fit without scrolling.
- **Fix**: Search through nested scroll containers that have no scrollable overflow, while leaving independently scrollable contents to their own container.

### PR: TBD — Anchor scrolling in vertical writing modes *(Active)*
- **Issue**: Visible content could jump when earlier columns grew in a vertical or sideways writing mode.
- **Why it existed**: Scroll anchoring only ran in horizontal writing mode and measured movement from the top edge.
- **Fix**: Measure from the scroller's block-start edge and adjust only its block-axis scroll offset.

### PR: TBD — Reveal the caret when script focuses an editor *(Active)*
- **Issue**: Focusing a partly visible contenteditable host could jump to the middle of the editing area even though the caret was already visible.
- **Why it existed**: Scripted focus used the host's whole border box as the scroll target.
- **Fix**: Use the selection focus in the host as the scroll target when it has a caret rectangle; otherwise keep the element-box behavior.

### PR: TBD — Align scroll targets inside CSS-scaled scrollers *(Active)*
- **Issue**: Focusing or scrolling to an element inside a scaled scroll container could overshoot and leave the target out of view.
- **Why it existed**: Scroll-into-view used viewport distances as local scroll offsets, and passed unscaled movement to outer scroll containers.
- **Fix**: Align in the scroller's local space for axis-aligned CSS scales, and map the resulting movement back to viewport space before aligning outer scrollers.

### [PR #257](https://github.com/geartentomushi/ladybird/pull/257) — Reveal offscreen targets as large as the scrollport *(Fixed upstream)*
- **Issue**: Nearest alignment left an offscreen target hidden when it was exactly as tall or as wide as the visible area, unlike Chrome and Firefox.
- **Why it existed**: CSSOM View's nearest-alignment steps distinguish smaller and larger targets but leave equal sizes unspecified.
- **Fix**: Upstream commit [`750972279be`](https://github.com/LadybirdBrowser/ladybird/commit/750972279be) now treats equal sizes as smaller for alignment and includes a regression test. The early fork pick is no longer needed.

### [PR #156](https://github.com/geartentomushi/ladybird/pull/156) — Align vertical text at fractional positions *(Active)*
- **Issue**: Vertical text in some absolutely positioned elements painted a pixel away from its background.
- **Why it existed**: The glyph painter turned the text around an enclosing device rectangle whose starting edge could be a pixel away from the snapped background.
- **Fix**: Use the same device-pixel rounding for the vertical text's starting edge and its background.

### [PR #172](https://github.com/geartentomushi/ladybird/pull/172) — Continue empty flex containers across columns *(Active)*
- **Issue**: A tall empty flex box overflowed one column instead of continuing into the next.
- **Why it existed**: Multicolumn layout treated every independent flex layout as a single unbreakable box.
- **Fix**: Continue empty flex boxes with sliced decorations at column boundaries. This change did not fragment items or boxes with cloned decorations.

### [PR #185](https://github.com/geartentomushi/ladybird/pull/185) — Continue simple column flex items across columns *(Active)*
- **Issue**: In a tall, single-line column flexbox, items with no content overflowed the column instead of continuing into the next one.
- **Why it existed**: The column layout could resume an empty flex container, but it could not resume at an item.
- **Fix**: Resume the same flex item in the next column without changing its flexed width, then place the remaining items in order. This handles tightly packed items with no contents or block-axis decorations or margins; it does not implement wrapping or forced or avoided item breaks.

### [PR #196](https://github.com/geartentomushi/ladybird/pull/196) — Continue row flex lines and parallel item streams across columns *(Active)*
- **Issue**: Row-direction flex containers (`flex-direction: row` / `row-reverse`) inside multicolumn layouts overflowed a single column instead of continuing their flex lines and parallel item streams into the next columns.
- **Why it existed**: Multicolumn layout could only resume empty flex containers and simple single-line column flex containers; row flex containers had no continuation token or per-item stream resumption.
- **Fix**: Added `BlockResume::InRowFlex` and row item-stream fragmentation in `FlexFormattingContext` and `BlockFormattingContext` to slice row flex lines and parallel items across fragmentainers, preserving item break tokens, aspect-ratio-expanded cross sizes, end decorations, and propagated `break-before` breaks. This takes `css/css-break/flexbox/` from 58 to 90 passing WPTs (+32, 0 regressions; 22/27 of F1; the remaining 5 F1 tests need out-of-flow absolute descendants inside fragmented flex items, tracked separately).

### [PR #270](https://github.com/geartentomushi/ladybird/pull/270) — Continue row flex items at the multicolumn limit *(Active)*
- **Issue**: Row flex content could repeat or move to the wrong column when a multicolumn container reached 1,000 columns.
- **Why it existed**: The last column has no height limit, so row flex layout started again instead of using its continuation.
- **Fix**: Resume from the last break and lay out only the remaining flex content in the final column.

### [PR #204](https://github.com/geartentomushi/ladybird/pull/204) — Continue `position: absolute` descendants of fragmented row flex boxes across columns *(Active)*
- **Issue**: Absolutely positioned elements inside a relatively positioned row flex container or fragmented row flex item did not continue into subsequent columns in multicolumn layouts, leaving overflowing strips instead of flowing across columns.
- **Why it existed**: Child fragmentainers created via `FragmentainerSpace::for_child` dropped `column_abspos`, `BlockFormattingContext` excluded breakable row flex containers from column containing-block registration, `FlexFormattingContext` did not register positioned row flex items as column containing blocks, and `measure_column_containing_block` always measured containing blocks as block formatting contexts.
- **Fix**: Propagated `column_abspos` through `FragmentainerSpace::for_child` and `layout_fragmented_child`, tracked `coordinate_space_box` on `ColumnAbsposContainingBlock` (and filtered unplaced entries in `resolve_column_abspos_positions`), registered breakable row flex containers and positioned row flex items as column containing blocks, and measured column containing blocks using their actual formatting context type. Takes `css/css-break/flexbox/` from 92 to 101 passing WPTs (+9, 0 regressions; 26/27 of F1, with only vertical-rl `multi-line-row-flex-fragmentation-057.html` remaining for vertical writing-mode fragmentation).

### [PR #207](https://github.com/geartentomushi/ladybird/pull/207) — Support column `position: absolute` fragmentation in vertical writing modes *(Active)*
- **Issue**: Absolutely positioned descendants inside vertical writing-mode multicolumn containers (such as `writing-mode: vertical-rl` fragmented row flex items) did not continue across columns and were offset off-screen.
- **Why it existed**: `BlockFormattingContext` gated column abspos collection on `self.run.pass.frame.is_physical()`, and `RunFragmentBuilder::adopt_column_abspos_contents` left adopted links without their containing block's first-fragment physical content size, causing reversed-axis frames (`vertical-rl`, `sideways-lr`, `sideways-rl`) to convert child offsets against a zero-sized containing block.
- **Fix**: Enabled column abspos collection for non-physical writing-mode frames and recorded each column containing block's `first_fragment_cells` so `adopt_column_abspos_contents` stamps the containing block's physical content size on adopted links. Takes `css/css-break/flexbox/` from 101 to 103 passing WPTs (+2, 0 regressions; completes 27/27 of F1 including `multi-line-row-flex-fragmentation-057.html` and `single-line-row-flex-fragmentation-031.html`).

### [PR #193](https://github.com/geartentomushi/ladybird/pull/193) — Preserve auto-margin alignment in fragmented column flexboxes *(Active)*
- **Issue**: An auto margin that centered an empty item or pushed it to the end could stop a single-line column flexbox from continuing across columns.
- **Why it existed**: The continuation path required tightly packed items, so it rejected the space created by auto-margin alignment.
- **Fix**: Account for resolved block-axis auto margins when checking the item stream. Fragment the flexbox and place each item at its aligned offset.

### [PR #211](https://github.com/geartentomushi/ladybird/pull/211) — Slice flex item padding across columns *(Active)*
- **Issue**: Block-axis padding on an empty item stopped a single-line column flexbox from continuing across columns.
- **Why it existed**: The item stream required undecorated items and treated their content edges as their outer edges.
- **Fix**: Include the padding in the item stream. Keep each padding edge together and paint it only on the fragment that contains it.

### [PR #227](https://github.com/geartentomushi/ladybird/pull/227) — Continue single-line column flexboxes with positioned children *(Active)*
- **Issue**: An absolutely positioned child could stop a single-line column flexbox from continuing across columns.
- **Why it existed**: The flex fragmentation check treated out-of-flow children as flex items, and the column layout did not register breakable column flexboxes as containing blocks for positioned children.
- **Fix**: Check only in-flow flex items for continuation, and register eligible column flexboxes with the existing positioned-child column layout.

### [PR #236](https://github.com/geartentomushi/ladybird/pull/236) — Continue fixed block-axis margins on column flex items *(Active)*
- **Issue**: Positive fixed block-axis item margins stopped single-line column flexboxes from continuing across columns.
- **Why it existed**: The column flex item stream rejected nonzero item margins.
- **Fix**: Count fixed margins as space between item fragments, allowing that space to continue across column boundaries without creating item boxes in columns occupied only by margins.

### [PR #246](https://github.com/geartentomushi/ladybird/pull/246) — Continue wrapped column flex items across columns *(Active)*
- **Issue**: Wrapped column flexboxes with simple items stayed in a single column instead of continuing into later columns.
- **Why it existed**: Column flex fragmentation only accepted a single item stream.
- **Fix**: Continue each flex line's item stream at the same column break, retaining a separate item cursor for each line. Defer cases that need independent padding breaks or fragmented item contents.

### [PR #262](https://github.com/geartentomushi/ladybird/pull/262) — Continue block children of column flex items across columns *(Active)*
- **Issue**: A column flex item with in-flow block children prevented its flexbox from fragmenting across columns.
- **Why it existed**: The column flex item stream only accepted leaf items and kept no continuation state for item contents.
- **Fix**: In fragmented column flexboxes, continue the block children independently of the flex item box, so overflowing contents can resume alongside the next items in the flex line. Reuse the detached overflow handoff so a following block can start after the flexbox even when item contents continue into later columns.
- **Fallbacks**: Keep the flexbox intact when its positioned descendants cannot use the column handoff, including in right-to-left columns and column groups adjacent to a spanner. A baseline-aligned flexbox that fits in the current column uses ordinary flex layout, even if its item contents overflow.

### [PR #281](https://github.com/geartentomushi/ladybird/pull/281) — Move size-contained column flex items across columns intact *(Active)*
- **Issue**: A size-contained item prevented its single-line column flexbox from continuing across columns (WPT `single-line-column-flex-fragmentation-026`).
- **Fix**: Break before the item when it does not fit. Lay it out intact in the next column, even if it is taller than that column, then resume the remaining items.

### [PR #155](https://github.com/geartentomushi/ladybird/pull/155) — Preserve fractional x-height in CSS lengths *(Active)*
- **Issue**: Shapes sized or positioned in `ex` units could be slightly too small or offset.
- **Why it existed**: Ladybird rounded the font's x-height to a layout pixel increment before multiplying it by the CSS length, which magnified small rounding errors.
- **Fix**: Keep the font's x-height unrounded when resolving `ex` and `rex` lengths.

### [PR #290](https://github.com/geartentomushi/ladybird/pull/290) — Keep inline floats aligned with trimmed line edges *(Active)*
- **Issue**: The first and last lines lost their leading, but a float could stay at the untrimmed edge and enlarge an auto-height formatting context.
- **Fix**: Fit floats against the untrimmed first line, then shift their placement and exclusion area by the start trim. Place floats after the last line at its trimmed end. The trim metrics come from [upstream Ladybird PR #16986](https://github.com/LadybirdBrowser/ladybird/pull/16986).
- **Scope**: Horizontal, unfragmented, unclamped inline layout.

### [PR #289](https://github.com/geartentomushi/ladybird/pull/289) — Preserve trimmed line height for list items *(Active)*
- **Issue**: An outside marker's full line height could enlarge a list item after its line was trimmed, leaving excess space between items.
- **Fix**: Port the marker sizing check from [upstream Ladybird PR #16986](https://github.com/LadybirdBrowser/ladybird/pull/16986). When trimming reaches a list item, keep its trimmed size instead of flooring it to the marker's untrimmed line height again.

### [PR #295](https://github.com/geartentomushi/ladybird/pull/295) — Skip first-line backgrounds on lines containing only MathML *(Active)*
- **Issue**: A `::first-line` background appeared behind a standalone inline formula.
- **Why it existed**: The background painter counted inline math boxes as first-line content even when they were the only content.
- **Fix**: Suppress the background when the first line contains only inline math boxes rather than moving it to a later line.

### [PR #287](https://github.com/geartentomushi/ladybird/pull/287) — Paint the `::first-line` background color *(Active)*
- **Issue**: The first-line background color computed correctly but was not painted, so `text-box-trim-first-line-pseudo-003` did not match its reference.
- **Fix**: Paint the solid background behind the first formatted line using its inline extent and the pseudo font's ascent and descent, aligned to the baseline positioned by the existing trim metrics from [upstream Ladybird PR #16986](https://github.com/LadybirdBrowser/ladybird/pull/16986).
- **Scope**: Background images and other box decorations are unchanged.

### [PR #282](https://github.com/geartentomushi/ladybird/pull/282) — Use the `::first-line` font for shaping and text-box trimming *(Active)*
- **Issue**: First-line font size and family computed correctly but did not affect glyphs, wrapping, or the root inline box's trim metrics.
- **Fix**: Shape and measure the first formatted line with its pseudo font. Resume with the ordinary font at the accepted break's text node and UTF-16 offset. Use the same first-line font for the root strut and the [upstream Ladybird PR #16986](https://github.com/LadybirdBrowser/ladybird/pull/16986) trim metrics. First-line background painting is separate.
- **Scope**: This handles lines made from direct text and forced breaks, including beside previously placed floats. Mixed inline content, floats in the inline content, fragmentation, line clamping, and optimized wrapping keep ordinary font layout.

### [PR #277](https://github.com/geartentomushi/ladybird/pull/277) — Paint foreground color on `::first-line` text *(Active)*
- **Issue**: `::first-line { color: … }` computed correctly but text on the first formatted line still painted in the ordinary text color.
- **Why it existed**: The paint recorder used only the text fragment's ordinary style.
- **Fix**: Apply the [first-line pseudo-element](https://drafts.csswg.org/css-pseudo-4/#first-line-styling)'s foreground color to inheriting first-line text. This fixes the forced-break and soft-wrap text trim reftests without changing trim geometry or font metrics.

### Trim text at the outer edges of block-in-inline content *(Active; PR pending)*
- **Issue**: A block nested inside a split inline could keep its leading even when it held its ancestor's first or last formatted line.
- **Why it existed**: The edge search stopped at the inline ancestor rather than looking for line content or block siblings before or after the split.
- **Fix**: Follow eligible block-in-inline content through the split inline when it is at the trimmed edge, respecting intervening content and decorations per [CSS Inline 3 §6.2](https://drafts.csswg.org/css-inline-3/#text-box-trim) and the [CSS 2 block-in-inline split rules](https://drafts.csswg.org/css2/#anonymous-block-level). The line metrics come from [upstream Ladybird PR #16986](https://github.com/LadybirdBrowser/ladybird/pull/16986).

### Preserve the start inset of sliced children in continued columns *(Active; PR pending)*
- **Issue**: A continued child block could lose its start inset even though its own start trim was limited to its first fragment.
- **Why it existed**: The resumed-column trim ignored start trimming requested by an intervening sliced block. The line metrics come from [upstream Ladybird PR #16986](https://github.com/LadybirdBrowser/ladybird/pull/16986).
- **Fix**: Use the decoration mode of the closest block requesting start trim. Keep the inset for sliced decorations, and continue trimming eligible column starts through cloned or end-only children, per the [CSS Inline 3 trim rules](https://drafts.csswg.org/css-inline-3/#text-box-trim), [CSS Fragmentation decoration rules](https://drafts.csswg.org/css-break-3/#break-decoration), and the [multicolumn model](https://drafts.csswg.org/css-multicol-1/#the-multi-column-model).

### Account for text trim when fitting continued lines at column ends *(Active; PR pending)*
- **Issue**: A line inside a continued child block or anonymous wrapper could be pushed to the next column even when it fit after column-end trimming.
- **Why it existed**: The fork's column fitting did not use the column-end trim for these lines. The line metrics come from [upstream Ladybird PR #16986](https://github.com/LadybirdBrowser/ladybird/pull/16986).
- **Fix**: Consider the trimmed edge when choosing a line break at the end of a horizontal column, and trim the retained line at that break. Preserve the child's own end trim and do not trim through retained block-end decoration, per [CSS Inline 3 §6.2](https://drafts.csswg.org/css-inline-3/#text-box-trim) and the [multicolumn model](https://drafts.csswg.org/css-multicol-1/#the-multi-column-model).

### Trim text at column starts through continued blocks *(Active; PR pending)*
- **Issue**: The first line of a continued child block or anonymous wrapper kept its top half-leading at a new column start.
- **Why it existed**: The root-line trimming from [upstream Ladybird PR #16986](https://github.com/LadybirdBrowser/ladybird/pull/16986) and the fork's column trimming did not carry the column's start edge through a continuation.
- **Fix**: Apply the column's start trim to its resumed line when no content or retained block decoration intervenes, per [CSS Inline 3 §6.2](https://drafts.csswg.org/css-inline-3/#text-box-trim) and the [multicolumn model](https://drafts.csswg.org/css-multicol-1/#the-multi-column-model).

### Trim text at column fragment edges *(Active; PR pending)*
- **Issue**: Text box trimming treated a multicolumn line list as one continuous box.
- **Why it existed**: The root-line trimming from [upstream Ladybird PR #16986](https://github.com/LadybirdBrowser/ladybird/pull/16986) did not account for fragment boundaries.
- **Fix**: Trim a multicolumn container's own lines per column, and trim a fragmented block's own lines per fragment with `box-decoration-break: clone`. Consider the final line's trimmed edge when fitting lines in a column.

### Trim the content edges of vertical inline boxes *(Active; PR pending)*
- **Issue**: Inline boxes in `vertical-rl` and `vertical-lr` ignored `text-box-trim` when sizing their content area.
- **Why it existed**: The inline box sizing code only used the font metrics from [upstream Ladybird PR #16986](https://github.com/LadybirdBrowser/ladybird/pull/16986) in horizontal writing.
- **Fix**: Size each vertical inline fragment from its selected font edges without changing line widths or moving text. In `vertical-lr`, block-start is the line-under edge.

### Trim the content edges of horizontal inline boxes *(Active; PR pending)*
- **Issue**: Horizontal inline boxes ignored `text-box-trim` when sizing their content area.
- **Why it existed**: The implementation in [upstream Ladybird PR #16986](https://github.com/LadybirdBrowser/ladybird/pull/16986) covered root lines, not non-root inline boxes.
- **Fix**: Use the selected font edges for each horizontal inline fragment's content box, without changing line height or moving the text. Vertical inline boxes and text decoration are separate.

### [PR #202](https://github.com/geartentomushi/ladybird/pull/202) — Trim the first and last lines of vertical blocks *(Active)*
- **Issue**: Blocks in `vertical-rl` and `vertical-lr` kept the extra space at their first and last lines even when authors requested text box trimming.
- **Why it existed**: The root-line trimming from [upstream Ladybird PR #16986](https://github.com/LadybirdBrowser/ladybird/pull/16986) covered only horizontal writing.
- **Fix**: Apply the CSS Inline 3 trimming rules in the block's writing mode. In `vertical-lr`, trim the first line at its line-under edge and the last line at its line-over edge.

### [PR #184](https://github.com/geartentomushi/ladybird/pull/184) — Invalidate cached layout when nested text trimming changes *(Active)*
- **Issue**: A change in inherited trim eligibility can leave nested lines at their old size.
- **Why it existed**: A block layout memo could match even after the set of sides to trim had changed.
- **Fix**: Include trim eligibility in the layout cache and in-flow reuse checks. Upstream supplies the underlying horizontal and nested block trim algorithm.

### [PR #166](https://github.com/geartentomushi/ladybird/pull/166) — Preserve horizontal text trimming around float clearance *(Active)*
- **Issue**: The presence of a float can change whether a trimmed line contributes clearance.
- **Why it existed**: The basic upstream horizontal block trim implementation does not cover floats among trimmed lines.
- **Fix**: Preserve the line-builder handling and float dependencies for trimmed lines with clearance.

### [PR #148](https://github.com/geartentomushi/ladybird/pull/148) — Scale SVG viewports under CSS zoom *(Active)*
- **Issue**: SVG shapes stayed too small under CSS zoom, including in two CSS masking tests.
- **Why it existed**: SVG lengths stayed in user units, but the viewport did not apply CSS zoom to those units.
- **Fix**: Size the outer SVG box in zoomed CSS pixels and map SVG user units through its viewport. Convert embedded HTML back to SVG user units so its CSS zoom is not applied twice.

### Honor CSS zoom in nested SVG clip paths on CSS boxes *(Active)*
- **Issue**: A nested SVG clip path clipped a zoomed CSS box to its unzoomed geometry.
- **Fix**: Resolve clip percentages and object bounding boxes in unzoomed user space, then apply the CSS box's zoom once to paint the clip chain.

### Report computed margins and padding on SVG graphics *(Active)*
- **Issue**: `getComputedStyle()` returned zero for margins and padding on SVG graphics even when nonzero values were specified.
- **Why it existed**: SVG graphics have paintable layout nodes, but do not use the CSS box model.
- **Fix**: Return the computed margins and padding for SVG elements without a CSS box, preserving used values for CSS boxes.

### Preserve SVG user-space lengths in computed styles *(Active)*
- **Issue**: A computed SVG length such as `stroke-width: 1px` was returned as `0.5px` at zoom 2.
- **Why it existed**: SVG user-space lengths are not scaled during style computation, but CSSOM divided them by the effective zoom anyway.
- **Fix**: Only undo zoom for properties that were scaled, and convert inherited lengths when they cross between CSS boxes and SVG user space.

### [PR #206](https://github.com/geartentomushi/ladybird/pull/206) — Preserve SVG lengths during transitions and animations *(Active)*
- **Issue**: At zoom 2, an SVG stroke-width transition from `6px` to `10px` reported `4px` at its midpoint instead of `8px`. Margins, padding, and animations with implicit endpoints also reported wrong values.
- **Why it existed**: Transitions and implicit endpoints already used SVG units, but explicit keyframes applied zoom and the style APIs divided sampled values by it.
- **Fix**: Keep these lengths in SVG units through keyframe computation, interpolation, and style reads, without changing zoomed CSS-box lengths.

### [PR #147](https://github.com/geartentomushi/ladybird/pull/147) — Keep the corners of thin SVG rectangle strokes *(Active)*
- **Issue**: A 1px stroked SVG rectangle, such as a frame drawn around content, had faint gray corners instead of solid square ones.
- **Why it existed**: Skia draws an anti-aliased stroke no wider than a device pixel as a hairline, which has no joins, so each corner pixel was only three quarters covered.
- **Fix**: Draw closed rectangle strokes with mitered corners that are at most one device pixel wide through Skia's rectangle drawing, which keeps the corners. Thicker, dashed, beveled and rounded strokes still use the path stroker.

### [PR #143](https://github.com/geartentomushi/ladybird/pull/143) — Reject misplaced spaces in SVG view fragments *(Active)*
- **Issue**: An SVG image could zoom to a view specified by a malformed `svgView()` fragment instead of showing its default view.
- **Why it existed**: The fragment parser trimmed whitespace where the SVG grammar does not allow it.
- **Fix**: Match the fragment syntax without trimming, while still allowing whitespace in parameters where their own rules permit it.

### [PR #139](https://github.com/geartentomushi/ladybird/pull/139) — Keep the first wheel scroll after navigation *(Active)*
- **Issue**: A wheel gesture immediately after navigation could dispatch a wheel event without scrolling the newly loaded page.
- **Why it existed**: The active document changed before its first display list reached the compositor, whose scroll tree still described the previous document.
- **Fix**: Invalidate asynchronous wheel routing when the new document becomes active, even if the old one has already unloaded. Retry the uncanceled wheel default action once the new frame is published, including when cached fonts defer the first paint.

### Balance paragraphs that fit within a line clamp *(Active; PR pending)*
- **Issue**: A paragraph that fit within its line clamp still skipped `text-wrap: balance`, even when the clamp did not hide text or add an ellipsis.
- **Why it existed**: Line-break optimization was disabled whenever a clamp was active.
- **Fix**: Check whether the unbalanced paragraph fits before the clamp changes it, then balance it normally if so.

### Put logical floats on the correct side of horizontal RTL lines *(Active; PR pending)*
- **Issue**: In an RTL block, a preformatted tab beside a logical start-side float did not match the same tab beside a right float.
- **Why it existed**: Float placement treated `inline-start` as left and `inline-end` as right regardless of the containing block's direction.
- **Fix**: Resolve logical float and clear sides using the horizontal containing block's direction in placement and intrinsic sizing. Tab measurement then uses the correct start-side intrusion without any change to tab stops.

### Keep preformatted lines beside floats *(Active; PR pending)*
- **Issue**: A forced break could move the next preformatted line below a float when preserved spaces overflowed the available width.
- **Why it existed**: Float fitting after a forced break required the entire next line to fit, even when its text did not wrap.
- **Fix**: Allow overflowing preformatted text to stay beside the float, without trimming its spaces or changing the fit check for wrapping text.

### Composite local SVG mask sources in CSS mask layers *(Active; PR pending)*
- **Issue**: Mask lists combining local SVG masks with one another or with images lost layers.
- **Why it existed**: Layout only resolved the first SVG mask URL on SVG graphics, and painting applied that resource separately from CSS image layers.
- **Fix**: Resolve local SVG references by mask layer on CSS and SVG targets, then composite their coverage with the other layers in list order.

### Resolve single same-document SVG masks on CSS boxes *(Active; PR pending)*
- **Issue**: A lone `mask-image: url(#id)` on a CSS block box was ignored, even when it named an SVG `<mask>`.
- **Why it existed**: CSS boxes only published local mask references from lists of two or more layers.
- **Fix**: Resolve a single local reference through the CSS mask layer path. A missing target or a target that is not an SVG `<mask>` contributes transparent black.

### Honor explicit mask modes on local SVG mask layers *(Active; PR pending)*
- **Issue**: A layer referencing an SVG `<mask>` always used the resource's `mask-type`, even if CSS explicitly selected alpha or luminance.
- **Why it existed**: SVG mask recording did not use the referencing layer's computed `mask-mode`.
- **Fix**: Apply explicit alpha or luminance per layer on CSS boxes and SVG graphics. Match-source still uses the resource's mask type.

### Paint CSS image masks on inline line fragments *(Active; PR pending)*
- **Issue**: Ordinary clipped CSS mask images were ignored on non-atomic inline boxes.
- **Why it existed**: CSS mask effects skipped these inlines, and mask image positioning used the union of the boxes rather than the individual line pieces.
- **Fix**: Record the mask for each inline piece. Slice the mask from a continuous strip for `box-decoration-break: slice`, or position it independently for `clone`.

### Keep masked backdrop-filter colors stable under rounded clips *(Active; PR pending)*
- **Issue**: A rounded overflow clip changed the colors of a masked backdrop filter even away from the rounded corners.
- **Why it existed**: Skia's source-over paths for rectangular and antialiased clips rounded partially transparent pixels differently.
- **Fix**: Use the same source-over calculation for masked backdrop layers at full element opacity with or without a rounded clip. Keep the upstream blend path when the element also has group opacity.

### Form backdrop roots for named view transitions *(Active; [PR #344](https://github.com/geartentomushi/ladybird/pull/344))*
- **Issue**: After the upstream sync, `view-transition-name-is-backdrop-filter-root.html` failed because a descendant's backdrop filter could sample outside the named element.
- **Why it existed**: The new backdrop-root check recognized filter-effects properties but omitted `view-transition-name`.
- **Fix**: Treat non-`none` `view-transition-name` and `will-change: view-transition-name` as backdrop roots, even when no view transition is active.

### Resolve external SVG mask fragments *(Active; PR pending)*
- **Issue**: A CSS mask URL naming a `<mask>` in an external SVG painted the SVG as an ordinary image.
- **Why it existed**: The image loader decoded the SVG document but mask painting did not distinguish the referenced resource from the image.
- **Fix**: Record the referenced mask in the decoded SVG document and composite its coverage as a mask layer. Other SVG fragments still use ordinary image rendering.

### Paint CSS image masks on block-in-inline pieces *(Active; PR pending)*
- **Issue**: A clipped CSS image mask on an inline could hide its in-flow block children completely.
- **Why it existed**: The inline's block-interruption placeholders were excluded from mask painting and their block geometry was absent from the mask bounds.
- **Fix**: Include the interrupting blocks in the mask bounds and record coverage on their anonymous block fragments as well as the inline's ordinary line pieces. This does not change column continuation layout.

### Continue blocks inside inlines across columns *(Active; PR pending)*
- **Issue**: A block inside an inline overran its column instead of continuing in the next column, even without a mask.
- **Why it existed**: Layout disallowed fragmentation in blocks that interrupted inline content, and its line break tokens could not resume a child block.
- **Fix**: Carry an interrupted block's continuation with its inline item position once its line is kept. Resolve mask coverage from the child fragment in the same column.
- **Verification**: In `multicol-unbreakable-own-line-root`, Chrome and Firefox both place two blocks in each of three columns, while the old Ladybird expectation put all six blocks in one column. The new expectation uses the three-column placement. The remaining masked raster mismatch in `mask-image-ib-split-2.html` is separate: with masks disabled, the test and reference render identically.

### Preserve mask positioning across interrupting block fragments *(Active; PR pending)*
- **Issue**: A sliced mask on a block-in-inline restarted its tiles and resolved its position independently in each column.
- **Why it existed**: Each interrupting mask band's clip also served as its positioning area.
- **Fix**: Position sliced masks over uninterrupted block bands stacked in flow order, excluding the column gaps. Clip to each physical band. Ordinary inline content starts a separate run; cloned masks still position independently per band.

### Fragment empty fixed-height blocks with CSS image masks *(Active; PR pending)*
- **Issue**: An empty, fixed-height block overflowed its column when given a CSS image mask; the same unmasked block continued in the next column.
- **Why it existed**: Layout prevented breaks after the contents of any block with an image mask, even if it had no contents.
- **Fix**: Allow an empty masked block to use the existing continuation for remaining box height. The mask still uses the union of its fragment border boxes.

### Preserve CSS image mask positioning across block fragments *(Active; PR pending)*
- **Issue**: A masked block split across columns positioned its mask against the rectangle enclosing both columns, including the gap.
- **Fix**: Lay out the sliced mask over the block's fragments in flow order and clip to each fragment. With `box-decoration-break: clone`, position the mask independently on each fragment.

### Trim trailing spaces across inline borders *(Active; PR pending)*
- **Issue**: A collapsible space before an inline border could remain at the end of a line.
- **Why it existed**: Edge-only fragments without a bidi position stopped the trailing-whitespace scan.
- **Fix**: Trim across unattached inline edges while keeping the border and shifting it past the removed space.

### Render vertical tab as a visible control *(Active; PR pending)*
- **Issue**: U+000B was invisible and forced a line break.
- **Why it existed**: Inline layout used Unicode's mandatory-break and ASCII whitespace classifications for U+000B.
- **Fix**: Treat U+000B as a symbol in CSS inline layout and shape its control picture without changing DOM offsets.

### Fetch CSS mask images with anonymous CORS *(Active)*
- **Issue**: CSS masks could use cross-origin images without the image server's permission.
- **Why it existed**: Masks used the same unrestricted image requests and resource cache entries as CSS backgrounds.
- **Fix**: Use anonymous CORS for mask images, with the containing document as the origin. Keep those requests separate from ordinary image loads.

### Collapse fully overflowing pre-wrap spaces consistently *(Active; PR pending)*
- **Issue**: Only some overflowing trailing spaces painted in wrapped `white-space: pre-wrap` text, even when the lines broke at the right places.
- **Why it existed**: The soft-wrap path dropped the overflowing space it broke at, but the final line kept that advance even when none of the trailing space fit.
- **Fix**: Also collapse the advance of wholly overflowing trailing ASCII spaces on the final line, without moving a line break or collapsing a space that fits.

### Hang trailing ideographic spaces *(Active; PR pending)*
- **Issue**: A trailing U+3000 could cause premature wrapping or count toward alignment with `white-space: pre-wrap`.
- **Why it existed**: Run fitting and emergency wrapping measured it as ordinary text, and line alignment only hung it in collapsing whitespace modes.
- **Fix**: Leave trailing U+3000 on the line without counting its hanging advance for fitting and alignment, including when emergency wrapping is enabled.

### Keep overflowing hanging spaces out of scrollable overflow *(Active; PR pending)*
- **Issue**: Trailing spaces in `white-space: pre-wrap` could create a scrollbar even when all the text fit.
- **Why it existed**: Overflow measurement included the full advance of the hanging spaces through line, text, and inline-box rectangles.
- **Fix**: Treat the overflowing portion of hanging spaces as ink overflow without changing painting, line breaks, or text geometry. Keep editable content scrollable so caret positions remain reachable.

### Keep zero-width spaces from increasing line height *(Active; PR pending)*
- **Issue**: Adding a zero-width space could make a line taller even though the character draws nothing.
- **Why it existed**: Font matching could select a fallback font for U+200B, and its metrics then contributed to the line's normal height.
- **Fix**: Use the style's line metrics for text runs consisting only of zero-width spaces with zero advance. Font selection, shaping, and soft wrap opportunities are unchanged.

### Justify preserved spaces and no-break spaces consistently *(Active; PR pending)*
- **Issue**: Justified `white-space: pre-wrap` text did not match equivalent text with no-break spaces.
- **Why it existed**: Trailing preserved ASCII spaces consumed justification space, and no-break spaces inside shaped runs were not justification opportunities.
- **Fix**: Exclude hanging ASCII advances from the soft-wrapped line's justification budget, justify no-break spaces without adding wrap opportunities, and distribute fractional spacing across the line.

### [PR #70](https://github.com/geartentomushi/ladybird/pull/70) — Avoid zero-width ellipse corner division *(Active)*
- **Issue**: A `clip-path` ellipse centered on a reference-box edge could crash WebContent.
- **Why it existed**: Corner radius resolution divided by a zero aspect ratio.
- **Fix**: Handle zero width before calculating the aspect ratio, preserving the existing zero-height fallback.

### Wrap Unicode space separators under `break-spaces` *(Active; PR pending)*
- **Issue**: Adjacent ideographic spaces could overflow as a group instead of wrapping after each separator.
- **Why it existed**: Chunking relied on the default Unicode boundaries, which can keep consecutive separators together.
- **Fix**: Add soft wrap opportunities after breakable Unicode space separators, including across inline boundaries. Keep their advances and preserve the rules for non-breaking separators.

### [PR #174](https://github.com/geartentomushi/ladybird/pull/174) — Compare WPT shape-outside curves without font antialiasing *(Active)*
- **Issue**: Two WPTs comparing near-equivalent float contours exceeded their pixel budget on antialiased glyph edges.
- **Fix**: Run WPT with monochrome glyph rendering, as Chrome's WPT runner does. Normal browsing retains antialiasing, and layout still uses the exact authored contours.
- **Nightly impact**: Fork nightly WPT shards use `Meta/WPT.sh`, so their expected results shift once when the new rasterization mode becomes the nightly baseline.

### [PR #114](https://github.com/geartentomushi/ladybird/pull/114) — Wrap text around repeating gradient alpha contours *(Active)*
- **Issue**: Repeating linear, radial, and conic gradients did not shape text around floats.
- **Fix**: Project the repeated analytic bands above `shape-image-threshold` and expand the contour by `shape-margin`. Apply the work cap independently to each float: live floats with matching resolved parameters share a projection, and an over-budget contour falls back to margin-box wrapping without affecting other floats.

### [PR #104](https://github.com/geartentomushi/ladybird/pull/104) — Wrap text around SVG image alpha contours *(Active)*
- **Issue**: SVG `url()` images did not shape text around floats.
- **Why it existed**: The shape code expected a decoded raster frame before layout knew the SVG viewport size.
- **Fix**: Rasterize the SVG at the float's used image reference-box size and use the shared alpha-row index, with bounded rasterization and alpha-scan work per layout update. Float placement and clearance still use the margin box.

### [PR #93](https://github.com/geartentomushi/ladybird/pull/93) — Wrap text around image alpha contours *(Active)*
- **Issue**: Image-valued `shape-outside` did not contribute a contour to float line wrapping.
- **Why it existed**: Float layout used only shape boxes and basic shapes; decoded image alpha was not passed to layout.
- **Fix**: Resolve decoded raster image runs and non-repeating gradient bands above `shape-image-threshold` into projected contours. Use anonymous CORS for URL images and reject opaque responses. Float placement and clearance still use the margin box.
- **Scope**: Raster `url()` images and non-repeating gradients. See PR #104 for SVG images and PR #114 for repeating gradients.
- **Memory limit**: Equivalent alpha thresholds share an index. If a frame cannot fit another index within its shared budget, text wraps around the float's margin box as it would for an unavailable image.

### [PR #130](https://github.com/geartentomushi/ladybird/pull/130) — Find narrow gaps between float contours *(Active)*
- **Issue**: Text could skip a fitting gap between curved float lobes even though the full line height fit.
- **Why it existed**: A line retry assumed that a contour interval with a blocked last position was blocked throughout.
- **Fix**: For paths whose pieces share a block span, sweep path-piece events and the left and right envelope switches, then search the combined intrusion when it is monotone. Float placement and clearance still use the margin box.
- **Limitations**: Inline-clipped paths, staggered path pieces, contours with more than 32 pieces, overlapping floats on the same side, and opposite-direction rounded intrusions use the previous retry. The near-cancel case (two opposing 10,000px contours with a 0.015625px shape margin) can still skip a fitting gap, just as on master.

### [PR #86](https://github.com/geartentomushi/ladybird/pull/86) — Apply shape-margin to float wrapping *(Active)*
- **Issue**: `shape-margin` was parsed but did not affect text wrapping.
- **Why it existed**: Float layout queried only the original shape contour.
- **Fix**: Project the expanded contour over each line range, clipped to the float's margin box. Float placement and clearance still use the original margin box.

### [PR #81 — Support half-border-box for float wrapping](https://github.com/geartentomushi/ladybird/pull/81) *(Active)*
- **Issue**: `shape-outside` did not accept `half-border-box`.
- **Why it existed**: The shape-box parser and float layout only handled the outer and inner box edges.
- **Fix**: Inset each border edge by half its used width and adjust the corner radii for the box contour.

### [PR #67](https://github.com/geartentomushi/ladybird/pull/67) — Wrap text around polygon and path floats *(Active)*
- **Issue**: Floats with `polygon()`, `path()`, or `shape()` still wrapped text as rectangles.
- **Why it existed**: The line-wrapping query did not resolve paths into contour edges.
- **Fix**: Resolve the basic shapes to paths and use the clipped extent of their edges over each line's block range.

### [PR #65](https://github.com/geartentomushi/ladybird/pull/65) — Wrap text around curved floats *(Active)*
- **Issue**: Floats with `circle()`, `ellipse()`, or rounded `inset()` still wrapped text as a rectangle.
- **Why it existed**: The line-wrapping bands could only represent rectangular contours.
- **Fix**: Resolve curved contours and calculate their widest point over the line's block range, without changing margin-box float placement or clearance.

### [PR #55](https://github.com/geartentomushi/ladybird/pull/55) — Wrap text around float reference boxes and insets *(Active)*
- **Issue**: Text wrapped around the full float even when a page set a smaller `shape-outside` box or inset.
- **Why it existed**: Ladybird parsed the property but used the float's rectangular margin box for both placement and line wrapping.
- **Fix**: Used the chosen box or rectangular inset for line wrapping and retrying lines, while keeping the margin box for float placement and clearance.

### [PR #58](https://github.com/geartentomushi/ladybird/pull/58) — Honor per-layer CSS mask modes for image masks *(Active)*
- **Issue**: CSS image masks using `mask-mode: luminance` revealed opaque dark pixels instead of hiding them.
- **Why it existed**: Every CSS image mask layer contributed its alpha channel, regardless of its mode.
- **Fix**: Convert each luminance layer to coverage before combining it with the other mask layers; ordinary images using `alpha` or `match-source` still use alpha.

### [PR #307](https://github.com/geartentomushi/ladybird/pull/307) — Allow `none` in either `light-dark()` image branch *(Active)*
- **Issue**: Backgrounds and list markers could not use an image in one color scheme and a transparent image in the other.
- **Why it existed**: The parser expected an image in both branches and rejected the `none` keyword.
- **Fix**: Accept `none` in either branch and resolve it to a transparent image with no natural size when its color scheme is selected.

### [PR #324](https://github.com/geartentomushi/ladybird/pull/324) — Reject `light-dark()` with `none` in CSS `cursor` *(Active)*
- **Issue**: `cursor` accepted `light-dark()` image branches containing `none`, regressing `/css/css-ui/parsing/cursor-invalid.html` after PR #307.
- **Why it existed**: `parse_cursor_property` reused the general `<image>` parser, which started accepting `none` inside `light-dark()` image branches in PR #307.
- **Fix**: Disallow `none` in `light-dark()` image branches when parsing `cursor` (including inside `image-set()`), while keeping `light-dark()` with `none` valid for general `<image>` properties and preserving existing gradient cursor support.

### Honor `image-orientation: none` for CSS images *(Active; PR pending)*
- **Issue**: A CSS mask still appeared flipped with `image-orientation: none`. The luminance fix in PR #58 exposed this existing gap.
- **Why it existed**: The CSS property was not implemented, so image decoders always applied the embedded orientation before CSS could use the image.
- **Fix**: Decode CSS images without their embedded orientation when requested, including for masks, backgrounds, and generated content. Keep the default orientation and always honor it for opaque cross-origin images.

### Reuse CSS image fetches when orientation changes *(Active; PR pending)*
- **Issue**: Changing only `image-orientation` could fetch the same CSS image again, even when an opaque cross-origin image had to keep its original appearance.
- **Why it existed**: The orientation setting selected both the decoded image and the network request.
- **Fix**: Reuse the original fetch for either orientation. Opaque images reuse the same decoded image, and eligible images can decode a different orientation from the original response.

### [PR #64](https://github.com/geartentomushi/ladybird/pull/64) — Honor CSS layout-box aliases for `mask-clip` and `mask-origin` *(Active)*
- **Issue**: On CSS layout boxes, `fill-box` clipped and positioned mask images against the border box.
- **Why it existed**: The mask painter only recognized background box names and treated the geometry-box aliases as unknown.
- **Fix**: Use the content box for `fill-box` and the border box for `stroke-box` and `view-box` on CSS layout boxes.

### Honor `mask-clip: no-clip` for CSS layout boxes and foreign objects *(Active; PR pending)*
- **Issue**: An image mask clipped overflowing content to the border box even with `mask-clip: no-clip`.
- **Why it existed**: The painter skipped rounded corners but still bounded the layer and its effect to the border box.
- **Fix**: Use the painted ink bounds for unclipped mask layers, separately from the box or SVG viewport that positions the image.

### Wrap before preserved spaces with `line-break: anywhere` *(Active; PR pending)*
- **Issue**: Text using `white-space: break-spaces` ignored `line-break: anywhere` before preserved spaces and tabs.
- **Why it existed**: Chunking and line fitting dropped the break opportunity before that whitespace.
- **Fix**: Carry those grapheme boundaries through to line fitting and intrinsic sizing.

### Allow emergency wrapping before preserved spaces *(Active; PR pending)*
- **Issue**: A preserved space could overflow a line under `white-space: break-spaces` even when emergency wrapping was enabled.
- **Why it existed**: The emergency wrap path only considered non-whitespace text.
- **Fix**: Allow the line to break before an overflowing preserved space or tab, and count the break for min-content sizing when the wrap mode requires it.
- **Upstream sync**: Upstream's step 4 code keeps short ASCII words in one piece under `word-break: break-all`, and line fitting then can't break inside them next to a preserved space. The fork splits those words into letters under `white-space: break-spaces`, as before.

### [PR #71](https://github.com/geartentomushi/ladybird/pull/71) — Paint CSS image masks on SVG graphics *(Active)*
- **Issue**: A shape or group inside an SVG ignored ordinary CSS image and gradient masks.
- **Why it existed**: SVG painting only recorded masks and clip paths that referenced SVG resources.
- **Fix**: Record CSS image layers when painting the SVG graphic, using its fill, stroke, and viewport boxes to place and clip the mask.

### Antialias SVG clip paths inside transformed groups *(Active; PR pending)*
- **Issue**: Edges clipped with `clip-path: url(#…)` could look jagged inside transformed SVG groups, including in SVG images.
- **Why it existed**: The renderer applied the clip path's transformed bounds as an extra clip, cutting into the edge pixels the path had already antialiased.
- **Fix**: Bound clip mask layers in whole device pixels, so the clip path alone sets edge coverage in inline SVG and SVG images.

### Include offset SVG text spans in clip path bounds *(Active; PR pending)*
- **Issue**: An offset `<tspan>` inside a clip path's `<text>` could disappear from the clipping silhouette.
- **Why it existed**: The clip bounds used only the parent text box's own glyph outlines, excluding descendant text boxes.
- **Fix**: Accumulate the transformed path bounds of visible descendant text boxes along with the parent text's bounds.

### [PR #14](https://github.com/geartentomushi/ladybird/pull/14) — Align flex items by their last baselines *(Active)*
- **Issue**: Flex containers using `align-items: last baseline` or `align-self: last baseline` misaligned items.
- **Why it existed**: Flexbox formatting context only computed first baselines, ignoring `last baseline`.
- **Fix**: Computed and aligned last baselines for flex items.

### [PR #17](https://github.com/geartentomushi/ladybird/pull/17) — Align grid items by their last baselines *(Partially superseded)*
- **Issue**: CSS Grid items using `last baseline` alignment were positioned using first baselines or start edges.
- **Why it existed**: Grid layout lacked last-baseline collection and alignment support.
- **Upstream**: `4b9591cc777` implements in-flow grid row last-baseline alignment; the fork uses upstream's eligibility and placement rules.
- **Retained**: Keep absolutely positioned grid children with `last baseline` self-end aligned even when they overflow, without changing explicit `safe` alignment.
- **Sync follow-up**: Upstream now places these children at their static position with their own self-alignment, which treated an overflowing `last baseline` as `safe`; the fork keeps them self-end aligned there too.

### [PR #352](https://github.com/geartentomushi/ladybird/pull/352) — Skip orthogonal scroll containers in block baselines *(Active)*
- **Issue**: An inline-block holding a `writing-mode: vertical-rl` child with `overflow: hidden` sat lower than the text beside it (`css-writing-modes/baseline-with-orthogonal-flow-001.html`).
- **Why it existed**: Upstream now gives every empty scroll container a last baseline at its bottom margin edge, including one that establishes an orthogonal flow, which has no baselines in its parent's block axis.
- **Fix**: A child that establishes an orthogonal flow no longer gets that margin-edge baseline, so its container takes its baseline from the content before it.

### [PR #21](https://github.com/geartentomushi/ladybird/pull/21) — Scroller item baselines & vertical central baselines *(Active)*
- **Issue**: Scrollable flex/grid items aligned to the wrong baseline, and vertical writing modes misaligned central-baseline items.
- **Why it existed**: Scroll containers synthesized a box-edge baseline instead of deriving it from content, and vertical central-baseline synthesis was missing.
- **Fix**: Derived flex scroller and vertical grid scroller baselines from content and added central-baseline alignment in vertical writing modes. Horizontal grid scrollers use upstream's last-baseline rules.
- **Sync follow-up**: Empty text editors reserve one line in their logical block axis and export both baseline coordinates, so typing in a vertical text input does not move adjacent content.

### Outside marker baselines for nested first lines *(Active)*
- **Issue**: Changing the font of a vertical list item shifted the outside marker relative to its box even when the marker and the nested first line kept their fonts.
- **Why it existed**: The marker reserved space around the list item's baseline instead of the nested line's baseline.
- **Fix**: Resolved the marker's line extents against the font of the line that receives it.

### Explicit alphabetic baselines for vertical inline-blocks *(Active)*
- **Issue**: A vertical inline-block aligned to the wrong position with `alignment-baseline: alphabetic`.
- **Why it existed**: Line layout exported the dominant baseline but discarded the alphabetic coordinate.
- **Fix**: Kept alphabetic coordinates alongside the dominant ones and used them for explicit alphabetic alignment.
- **Upstream sync**: Upstream's step 4 code keeps nearby floats inline in the rarely used part of a block's layout memo. Since the kept alphabetic coordinates make that part common, the fork stores those floats out of line, which keeps memo memory within the per-box budget.

### [PR #27](https://github.com/geartentomushi/ladybird/pull/27) — Keep displaced atomic inlines in `line-clamp` line height *(Active)*
- **Issue**: Clamped lines (`-webkit-line-clamp` / `line-clamp`) collapsed in height when a block ellipsis displaced an atomic inline (like an inline-block or image).
- **Why it existed**: Removing the displaced fragment dropped its contribution from the clamped line's height calculation.
- **Fix**: Preserved displaced atomic inlines' height contribution on the clamped line.

### [PR #35](https://github.com/geartentomushi/ladybird/pull/35) — Shim baseline-aligned grid items during row track sizing *(Active)*
- **Issue**: Grid rows containing baseline-aligned items with different ascents/descents clipped or overlapped content.
- **Why it existed**: Row track sizing did not include the baseline shim (extra space needed to line up baselines across items in the same row).
- **Fix**: Included baseline alignment shims when computing grid row track sizes.

### Align first baselines across horizontal grid columns *(Active)*
- **Issue**: Items in horizontal grids could fail to line up by their text baselines, and columns sized to their contents could be too narrow.
- **Why it existed**: The grid only lined up column baselines in vertical writing modes and did not reserve space for those shifts in horizontal grids.
- **Fix**: Line up compatible items by their first baselines within each column, and make room for the shifts when sizing columns to their contents.

### Fixed-height flex and grid item baseline probes *(Active)*
- **Issue**: Rows with baseline-aligned, fixed-height flex or grid items could be too tall or too short.
- **Why it existed**: Row sizing measured the items as auto-height, even when their used heights positioned their contents differently.
- **Fix**: Measured their baselines at the definite content height, applying min/max height and box sizing.

### Column subgrid baseline probes *(Active)*
- **Issue**: A baseline-aligned column subgrid could make its parent row too short or too tall.
- **Why it existed**: The row-sizing baseline probe laid out the subgrid without the parent columns it inherits.
- **Fix**: Measured its baseline with the parent grid's resolved columns.

### [PR #162](https://github.com/geartentomushi/ladybird/pull/162) — First-baseline shims for columns in vertical grids *(Active)*
- **Issue**: Items aligned by their baselines could stick out of an intrinsically sized grid column in vertical writing modes.
- **Why it existed**: Column sizing ignored the extra room that moving an item to its shared baseline takes.
- **Fix**: Included the baseline shift in each item's intrinsic contribution to the column it spans.

### Fork sync follow-up — Restore CSS Grid baseline alignment *(Active)*
- **Issue**: Nightly run 50220476489 found baseline alignment regressions in flex and scrollable grid items and in grids with vertical writing modes.
- **Fix**: Measure fixed-height containers at their definite height for last-baseline shims, align scrollable grid items by their clamped content baselines, and account for vertical first baselines when sizing rows. In horizontal grids, synthesize a missing vertical-lr column baseline at the item's line-under edge.
- **Upstream**: Adapted the vertical row shims and vertical-lr synthesis from `d459532974a` and `2b1a82f50f8` to the fork's existing probes and subgrid baseline sharing.

### [PR #40](https://github.com/geartentomushi/ladybird/pull/40) — Improve short final lines with `text-wrap: pretty` *(Active)*
- **Issue**: Paragraphs using `text-wrap: pretty` still ended with abrupt, very short last lines.
- **Why it existed**: Ladybird understood the CSS `text-wrap: pretty` setting but used its normal greedy line-wrapping rules.
- **Fix**: Tried moving text from the previous line when that makes the last line less abrupt without adding an extra line or overflowing.

### [PR #51](https://github.com/geartentomushi/ladybird/pull/51) — Load web fonts that only a line's strut uses *(Active)*
- **Issue**: A web font set on a block or inline box with no text of its own (for example, a row of icons, images or inline-blocks) never downloaded, so the line height and `vertical-align: text-top` / `text-bottom` used the fallback font's metrics and boxes were placed a few pixels off.
- **Why it existed**: Ladybird only started a web font download when a character was shaped with it or a length read its metrics. The invisible "strut" each line starts with also reads the font's ascent and descent, but it did not ask for the download.
- **Fix**: Building a line's strut, for the block or for an inline box, now asks for the font's load the same way shaped text does, so the font loads (and delays the load event) and the line is laid out again with its real metrics.

### [PR #56](https://github.com/geartentomushi/ladybird/pull/56) — Remember element sizes for `contain-intrinsic-size: auto` *(Active)*
- **Issue**: Elements using `contain-intrinsic-size: auto <length>` collapsed to their fallback length when their contents were skipped (such as `content-visibility: hidden`) instead of keeping the size they had when rendered.
- **Why it existed**: Ladybird parsed the `auto` keyword on `contain-intrinsic-*` properties but did not track an element's last remembered size across frames, writing-mode changes, or disconnect/reconnect.
- **Fix**: Recorded each rendered element's logical inline/block content size at the ResizeObserver timing point in the layout arena, preserved it across same-frame reconnects (forgetting it after a disconnected rendering update or when `auto` is removed), and applied it during intrinsic size resolution when contents are skipped.

### [PR #63](https://github.com/geartentomushi/ladybird/pull/63) — Implement `content-visibility: auto` skipping, relevancy, and `ContentVisibilityAutoStateChangeEvent` *(Active)*
- **Issue**: Off-screen elements with `content-visibility: auto` were always laid out instead of skipping their contents, never fired `contentvisibilityautostatechange`, and geometry APIs or `scrollIntoView()` / text-fragment navigation did not reveal or force layout under skipped subtrees.
- **Why it existed**: Ladybird only skipped contents for `content-visibility: hidden` and had no relevancy tracking (viewport proximity, focus, selection, top layer, view transitions, anchors), no `ContentVisibilityAutoStateChangeEvent` interface, and no forced-layout path for geometry queries.
- **Fix**: Added `ContentVisibilityAutoStateChangeEvent` and `oncontentvisibilityautostatechange`, tracked live relevancy on `DOM::Element` and published it into Rust layout planning so irrelevant `auto` boxes skip descendants with dynamic size containment, wired `scrollIntoView()` and text-fragment navigation to reveal skipped `auto` ancestors, and added forced-layout support for DOM geometry queries under skipped subtrees.
- **Sync follow-up**: Register the event handler content attribute in Rust so it runs and is recognized as a Trusted Types script sink.

### [PR #89](https://github.com/geartentomushi/ladybird/pull/89) — Keep overflow visible from offscreen `content-visibility: auto` boxes *(Active)*
- **Issue**: Visible content disappeared when its container scrolled offscreen, even though `overflow-clip-margin` let the content extend into view.
- **Why it existed**: The viewport proximity check used the size of the container's box and ignored how far it allowed its contents to paint.
- **Fix**: Check the same overflow clip edge that painting uses, including the margin, when deciding whether to skip a paint-contained box's contents.

### [PR #95](https://github.com/geartentomushi/ladybird/pull/95) — Keep content visible inside an ancestor's overflow clip margin *(Active)*
- **Issue**: A box using `content-visibility: auto` could disappear even when it was visible inside an ancestor's overflow clip margin.
- **Why it existed**: The visibility check treated the ancestor's own bounds as its clip and ignored the extra space where it let content paint.
- **Fix**: Check the ancestor's actual overflow clip, including its margin, before skipping the box's contents.

### [SVG group reveal](https://github.com/geartentomushi/ladybird/compare/master...devin/task-39-svg-content-visibility-reveal) — Reveal SVG groups when their children scroll into view *(Active)*
- **Issue**: A skipped SVG group with `content-visibility: auto` stayed blank when an offset child scrolled into view but the group origin did not.
- **Why it existed**: An SVG group's bounds come from its children, so skipping them erased the bounds used to decide when to reveal the group.
- **Fix**: Retain the group's child-derived bounds while its children are skipped. If its subtree changes, discard the saved bounds and measure the group again once.

### [PR #73](https://github.com/geartentomushi/ladybird/pull/73) — Force layout for CSSOM/scroll/`<img>` APIs and preserve scroll offsets in skipped `content-visibility` subtrees *(Active)*
- **Issue**: `clientWidth`/`clientHeight`, `scrollLeft`/`scrollTop`/`scrollWidth`/`scrollHeight`/`scroll()`, `getComputedStyle()` for layout-dependent properties, and `<img>` `x`/`y`/`width`/`height` returned `0` or unresolved values inside skipped `content-visibility` subtrees, and hiding a scroll container with `content-visibility: hidden` reset its scroll offset to `0` when shown again.
- **Why it existed**: Those geometry/CSSOM entry points did not force layout through skipped `content-visibility` ancestors or self, and `update_scrollable_overflow()` clamped stored scroll offsets to `0` while descendants were skipped.
- **Fix**: Wired `ScopedForcedContentVisibilityLayout` into `Element::client_*`, `Element::scroll_*`/`scroll()`, `CSSStyleProperties` resolved-value lookup, and `HTMLImageElement` dimensions/`x`/`y`, and skipped scroll-offset clamping in `update_scrollable_overflow()` while a scroll container's contents are skipped.

### [PR #332](https://github.com/geartentomushi/ladybird/pull/332) — Restore forced layout for `offset*` and `<img>` `x`/`y` in skipped `content-visibility` subtrees *(Active)*
- **Issue**: Reading `offsetParent`, `offsetTop`, `offsetLeft`, `offsetWidth`, `offsetHeight`, or `<img>` `x`/`y` inside a `content-visibility: hidden` subtree returned `null`/`0` instead of forcing layout, and querying `offsetWidth` on a slotted top-layer popover under a `content-visibility: hidden` ancestor could briefly unskip it.
- **Why it existed**: During the upstream sync (PR #326), the Rust CSSOM View migration left `offset*` and `HTMLImageElement` `x`/`y` reads outside `with_element_geometry_layout()`, omitted those `GeometryRead` variants from C++ `web_dom_with_element_geometry_layout()`, and gated `content-visibility: hidden` top-layer ancestor skipping on `!content_visibility_force_layout` in `has_unrendered_flat_tree_ancestor()`.
- **Fix**: Wrapped `offset_size`, `offset_parent`, `offset_position`, and `image_position` in `with_element_geometry_layout()`, mapped the missing `GeometryRead` variants in `Element.cpp`, and kept `skips_contents()` unconditional for `content-visibility: hidden` top-layer ancestors during forced layout.

### [PR #77](https://github.com/geartentomushi/ladybird/pull/77) — Skip top-layer elements under skipped `content-visibility` ancestors *(Active)*
- **Issue**: Modal `<dialog>` and popover elements placed in the top layer still rendered on screen even when a flat-tree ancestor had `content-visibility: hidden` (including after slotting or `moveBefore()`), and slotted top-layer descendants did not always keep `content-visibility: auto` ancestors relevant.
- **Why it existed**: Top-layer planning only checked `display: none` on flat-tree ancestors, not `content-visibility` skipping, and ancestor style/slot/move changes did not trigger a top-layer viewport replan.
- **Fix**: Extended `has_unrendered_flat_tree_ancestor()` in the Rust layout planner to skip top-layer elements under `content-visibility: hidden` or irrelevant `content-visibility: auto` ancestors, updated flat-tree top-layer relevancy and viewport proximity checks in `Element`, and re-evaluated open top-layer elements in `Document::process_pending_top_layer_layout_changes()`.

### [PR #83](https://github.com/geartentomushi/ladybird/pull/83) — Match container queries for pseudo-elements of slotted elements *(Partially superseded)*
- **Issue**: Rules such as `@container (...) { ::slotted(span)::before { ... } }` did not apply in shadow trees.
- **Why it existed**: The selector parser rejected pseudo-element chains that started with `::slotted()`.
- **Upstream**: `a744c2e0d6d` permits `::before`, `::after` and `::marker` after `::slotted()` and tests container matching for `::slotted()::before`. `51276a546ad` looks up named `@position-try` fallbacks from the declaring stylesheet.
- **Retained fix**: Extend the selector chains to `::details-content`, `::placeholder` and `::file-selector-button`, and use the slotted subject for matching and invalidating backed pseudo-elements. Preserve the declaring scope when a child explicitly inherits `position-try-fallbacks`, and update inherited readers when a parent's effective fallback scope changes.

### [PR #85](https://github.com/geartentomushi/ladybird/pull/85) — Force layout for `checkVisibility()` inside skipped `content-visibility: auto` subtrees *(Active)*
- **Issue**: `Element.checkVisibility()` returned `false` by default for elements inside offscreen or nested `content-visibility: auto` containers, even when `{ contentVisibilityAuto: true }` was not requested.
- **Why it existed**: `Element::check_visibility()` checked for an associated layout box before forcing layout through skipped `content-visibility: auto` ancestors, so skipped descendants had no layout node and failed step 1.
- **Fix**: Wired `ScopedForcedContentVisibilityLayout` into `Element::check_visibility()` when an element lacks a committed box (with a fast-path return for `content-visibility: hidden` ancestors), so skipped `content-visibility: auto` descendants still resolve their boxes and CSS visibility while `{ contentVisibilityAuto: true }` continues to report `false`.

### Commits `4168eb6fca` & `5617099320` — Test coverage for WebKit clip and font-feature aliases *(Active)*
- **Issue**: Needed regression coverage to ensure `-webkit-background-clip` and `-webkit-font-feature-settings` aliases render properly.
- **Why it existed**: Alias rendering behavior lacked dedicated ref/text tests.
- **Fix**: Added separate rendering tests for WebKit clip and font-feature aliases.

### [PR #160](https://github.com/geartentomushi/ladybird/pull/160) — `text-decoration-inset` parsing and animation *(Active)*
- **Issue**: Pages setting `text-decoration-inset` (to shorten or lengthen underlines) had the declaration dropped, so `getComputedStyle` and animations of it did not work.
- **Why it existed**: Ladybird did not know the CSS Text Decoration 4 `text-decoration-inset` property at all.
- **Fix**: Added the property (`auto`, or one or two lengths/percentages, negatives allowed), its computed value, and interpolation where `auto` turns into a length when animated against one.

### [PR #161](https://github.com/geartentomushi/ladybird/pull/161) — `text-decoration-inset` painting *(Active)*
- **Issue**: `text-decoration-inset` parsed but every underline, overline and line-through still ran the full length of its text.
- **Why it existed**: The decoration painter always drew lines from the start to the end of each text fragment.
- **Fix**: Lines now start and end inset (or extended, for negative values) at the decorated box's start and end, across line breaks, right-to-left and vertical text, `box-decoration-break: clone`, percentages and SVG text.

### [Anchor fallback after scrolling](https://github.com/geartentomushi/ladybird/pull/183) — Recheck anchor position fallbacks after scrolling *(Active)*
- **Issue**: An anchored popup could move outside its containing box when scrolling, even when a different position would still fit.
- **Why it existed**: Scrolling moved the popup visually without rechecking its position against the available space.
- **Fix**: Recheck position options against the scrolled anchor geometry and keep the current option when it still fits.
- **Sync regression coverage**: `anchor-fallback-scroll-order-and-visible-overflow.html` verifies that a successful fallback remains in use while it still fits, even when `position-try-order` would now prefer another option.

### [PR #334](https://github.com/geartentomushi/ladybird/pull/334) — Keep intermediate anchor fallbacks from sticking *(Active)*
- **Issue**: A transient fallback could persist after sequential scroll offsets or an anchor size change.
- **Why it existed**: Forced intermediate layouts overrode the option recorded at resize observation. A geometry read in the next animation frame could also consume a previous frame's layout before it recorded its option.
- **Fix**: Prefer the last recorded option. Keep layout in step with resize observation for documents already using position options, and record options when a flown layout completes at the rendering boundary.

### [PR #335](https://github.com/geartentomushi/ladybird/pull/335) — Use the scrollable containing block for position areas *(Active)*
- **Issue**: An anchored box inside a positioned scroller could be moved above the viewport of the scroller even when there was space below the anchor.
- **Why it existed**: Position-area layout used the local padding box rather than the extent of the scrollable content.
- **Fix**: Use the scrollable containing block derived from the normal-flow content and padding before laying out anchored descendants.

### [PR #336](https://github.com/geartentomushi/ladybird/pull/336) — Honor position-area inset and overflow alignment *(Active)*
- **Issue**: An auto inset could make normal alignment act like explicit anchor centering, and `unsafe normal` could incorrectly shift overflowing boxes.
- **Why it existed**: The upstream alignment code treated implicit and explicit anchor centering alike, and discarded the explicit overflow modifier for normal alignment.
- **Fix**: Keep the one-auto-inset exception for explicit anchor centering and honor unsafe alignment on a position area.

### [PR #337](https://github.com/geartentomushi/ladybird/pull/337) — Align anchor-positioned boxes with their scrolled anchors *(Active)*
- **Issue**: A centered popup could shift away from a scrolled anchor, including when that anchor was itself anchor-positioned.
- **Why it existed**: Layout clamped the popup using the anchor's unscrolled position and did not account for scroll adjustments inherited through an anchor chain.
- **Fix**: Include chained scroll adjustments when correcting anchor geometry, and clamp anchor-centered placement before painting applies the scroll adjustment.

### [PR #217](https://github.com/geartentomushi/ladybird/pull/217) — Keep anchors available inside columns *(Active)*
- **Issue**: An absolutely positioned box inside a column could lose its anchor's position and size.
- **Why it existed**: Column continuation delayed laying out the positioned box that contained the anchor until after the other box looked it up.
- **Fix**: Lay out anchor providers before lookups that happen inside the column, while still allowing continuations when lookups happen after column layout.

### [PR #228](https://github.com/geartentomushi/ladybird/pull/228) — Expose visual SVG character geometry for bidirectional text *(Active)*
- **Issue**: SVG text query APIs (`getExtentOfChar`, `getStartPositionOfChar`, `getEndPositionOfChar`) returned left-to-right logical coordinates instead of visual positions for Hebrew, Arabic, and mixed-direction text, and `direction="rtl"` anchored `text-anchor` on the wrong edge.
- **Why it existed**: SVG text layout shaped every run left-to-right with `TextType::Common` without running the Unicode Bidirectional Algorithm, walked shaped glyphs assuming code-unit order, and returned `(x, y)` / `(x + width, y)` for start and end positions regardless of character direction.
- **Fix**: Resolved bidi levels and visual run order per SVG text chunk using ICU, shaped each directional run with explicit `Ltr`/`Rtl` direction, populated logical-index character cells with visual positions and `is_rtl` flags, flipped `text-anchor` for RTL direction, and swapped start/end edges for RTL characters in `SVGTextContentElement`.

### [PR #263](https://github.com/geartentomushi/ladybird/pull/263) — Support inline SVG text paths *(Active)*
- **Issue**: SVG `<textPath>` ignored inline path data and used only referenced geometry.
- **Why it existed**: Layout received the reference but not the `path` attribute, and start/end character queries returned positions from before path placement.
- **Fix**: Prefer inline path data when it has valid segments, relayout when it changes, and report the character positions along the chosen path.
- **Out of scope**: SMIL animation of `path` and `startOffset` remains unsupported; three assertions in `textpath-path-attr-smil.tentative.html` remain for follow-up.

### [PR #268](https://github.com/geartentomushi/ladybird/pull/268) — Animate inline SVG text paths with SMIL *(Active)*
- **Issue**: SVG text stayed on the original path and at the original offset when an animation tried to move it.
- **Why it existed**: SMIL looked up CSS properties, but `path` and `startOffset` on `<textPath>` are SVG attributes.
- **Fix**: Sample the attributes on the SVG animation clock and lay out the text with the sampled values without changing the original attributes.

---

## CSSOM & Style Performance

### [PR #314](https://github.com/geartentomushi/ladybird/pull/314) — Restrict styles and animations on list markers *(Active)*
- **Issue**: List markers could pick up unsupported settings, such as positioning and list-style changes, both from style rules and from animations.
- **Why it existed**: The style engine had no list of applicable properties for `::marker`.
- **Fix**: Use the same allowlist for marker declarations, transitions, and animation effects. List styles still belong on the list item.

### [PR #312](https://github.com/geartentomushi/ladybird/pull/312) — Detect font-relative cycles in registered custom properties *(Active)*
- **Issue**: A registered length could supply `font-size` or `line-height` while depending on the same property, returning a length instead of falling back.
- **Why it existed**: The custom-property resolver detected substitution cycles but did not track registered lengths' dependencies on font size and line height.
- **Fix**: Detect cycles through the font properties and resolve cyclic declarations as invalid at computed-value time, preserving typed initial or inherited values and normal `var()` fallbacks for declarations outside the cycle.

### [PR #323](https://github.com/geartentomushi/ladybird/pull/323) — Resolve registered font-size math inputs against the parent font *(Active)*
- **Issue**: A registered calculation such as `calc(1px * tan(atan2(1em, 1px)))` was treated as cyclic when used for `font-size`.
- **Why it existed**: Cycle detection treated font-relative inputs to number- or angle-producing math the same as font-relative lengths in the result.
- **Fix**: Use the parent font for those math inputs when feeding `font-size`, while retaining cycles for relative lengths that feed back into the font or line height.

### [PR #311](https://github.com/geartentomushi/ladybird/pull/311) — Preserve computed CSS background longhand lists *(Active)*
- **Issue**: `getComputedStyle()` reported extra or missing values for background settings when their lists were shorter or longer than the image list. Explicitly inheriting a list could also lose entries.
- **Why it existed**: Ladybird matched those lists to the image count before storing the computed style.
- **Fix**: Keep the original list lengths in computed style. When painting, continue to repeat short lists and ignore extra entries according to the image count.

### [PR #309](https://github.com/geartentomushi/ladybird/pull/309) — Reject structural and tree-based pseudo-classes after `::part()` *(Active)*
- **Issue**: CSS selectors such as `::part(mypart):first-child`, `::part(mypart):has(p)`, and `::part(mypart):not(:first-child)` were accepted instead of rejected, and forgiving `:is()` / `:where()` selectors containing disallowed inner selectors after `::part()` reported `CSS.supports()` as true.
- **Why it existed**: The Rust selector parser allowed any pseudo-class after `::part()` without checking CSS Shadow Parts Level 1 restrictions on structural and tree-information pseudo-classes or propagating `::part()` context into nested `:not()`, `:is()`, and `:where()` arguments.
- **Fix**: Reject tree-structural and tree-information pseudo-classes (`:empty`, `:first-child`, `:first-of-type`, `:last-child`, `:last-of-type`, `:nth-child()`, `:nth-last-child()`, `:nth-last-of-type()`, `:nth-of-type()`, `:only-child`, `:only-of-type`, `:root`, `:host`, `:has()`, `:scope`) and non-pseudo-class simple selectors after `::part()` and inside nested `:not()`, `:is()`, and `:where()` arguments, while keeping local state pseudo-classes (`:hover`, `:focus`, `:dir()`, `:lang()`, `:state()`, etc.) valid and preserving forgiving `:is()`/`:where()` parsing.

### [PR #313](https://github.com/geartentomushi/ladybird/pull/313) — Expose the CSS view-transition rule *(Active)*
- **Issue**: Scripts could not read the `@view-transition` rule or its descriptors from a stylesheet.
- **Why it existed**: The CSS parser treated the rule as unknown and the browser had no corresponding CSSOM interface.
- **Fix**: Parse the rule and expose its read-only `navigation` and `types` values. This does not start transitions between documents.

### [PR #305](https://github.com/geartentomushi/ladybird/pull/305) — Support singular `position-visibility` keywords *(Active)*
- **Issue**: CSS declarations and Typed OM rejected `anchor-valid` and `anchor-visible`, and computed style returned the obsolete plural default.
- **Why it existed**: The property grammar and parser still used the old plural spellings.
- **Fix**: Accept the singular keywords and serialize combinations in grammar order: `anchor-valid anchor-visible no-overflow`.

### Keep native widget frames after CSS rollback *(Active; PR pending)*
- **Issue**: Form controls could lose their native frame when author styles reverted both a logical border property and its physical counterpart.
- **Why it existed**: The cascade treated an internal default used to reset the pair as an author value that disables native appearance.
- **Fix**: Keep applying the default to the property pair without attributing it to the author. Values from a lower author layer still disable native appearance.

### [PR #254](https://github.com/geartentomushi/ladybird/pull/254) — Resolve registered CSS URLs against their declaring stylesheet *(Active)*
- **Issue**: A registered CSS custom property could load an image from the page's directory instead of the stylesheet's directory.
- **Why it existed**: The browser lost track of the stylesheet when it computed the custom property's value.
- **Fix**: Resolve registered URLs using the stylesheet that declared them before substituting them into other properties. Unregistered values still use the base of the declaration that consumes them.

### [PR #230](https://github.com/geartentomushi/ladybird/pull/230) — Parse the SVG `marker` properties *(Fixed upstream)*
- **Issue**: `marker`, `marker-start`, `marker-mid` and `marker-end` were unknown, so style declarations, SVG `marker-*` attributes and `getComputedStyle()` ignored them (computed `marker: none` failed).
- **Why it existed**: The properties were never added to the CSS property list; upstream has them only in its unmerged SVG marker painting PR ([LadybirdBrowser/ladybird#16396](https://github.com/LadybirdBrowser/ladybird/pull/16396)).
- **Fix**: Cherry-picked that PR's cascade commits: the three inherited `none | <url>` longhands, the `marker` shorthand that sets all three, and the SVG presentation attributes. Markers are still not placed or painted.
- **Upstream**: [`276f04d3bd`](https://github.com/LadybirdBrowser/ladybird/commit/276f04d3bd), [`f1f088ba1c`](https://github.com/LadybirdBrowser/ladybird/commit/f1f088ba1c) and [`79ad5935b6`](https://github.com/LadybirdBrowser/ladybird/commit/79ad5935b6) landed the same longhands, shorthand and presentation attributes. The fork now uses upstream's code.

### Interpolate registered transform custom properties *(Active; PR pending)*
- **Issue**: Registered transform custom properties jumped to the end value instead of animating smoothly.
- **Why it existed**: The custom-property animation path did not recognize transform functions or transform lists as values it could interpolate.
- **Fix**: Use the transform interpolation rules for registered transform values, including matrix fallback for differing functions, and combine additive transform lists without treating invalid values as transforms.

### Parse CSS text-overflow strings *(Active; PR pending)*
- **Issue**: Style declarations and computed-style queries rejected string values for `text-overflow`.
- **Why it existed**: The property accepted only the `clip` and `ellipsis` keywords.
- **Fix**: Accept strings and preserve them through the cascade and CSS serialization. This does not paint the marker.

### [PR #178](https://github.com/geartentomushi/ladybird/pull/178) — Parse and compute `text-combine-upright` *(Active)*
- **Issue**: Pages could not set or read `text-combine-upright` through CSSOM.
- **Why it existed**: Ladybird did not recognize the property.
- **Fix**: Accept `none` and `all`, default to `none`, and preserve the keyword through inheritance and computed-style reads. Combining glyphs in vertical text is separate.

### [PR #175](https://github.com/geartentomushi/ladybird/pull/175) — Resolve `contrast-color(currentcolor)` at used-value time *(Partially superseded)*
- **Issue**: `contrast-color(currentcolor)` on light/white text resolved to white instead of black on color properties like `background-color`, `border-color`, `outline-color`, `text-decoration-color`, shadows, and `drop-shadow()`.
- **Why it existed**: Computed-value absolutization resolved `contrast-color(...)` even without a `currentcolor` context, causing `currentcolor` to fall back to black and pick white as its contrasting color. `getComputedStyle(el).filter` also only substituted a bare `currentcolor` keyword in `drop-shadow()`.
- **Upstream**: `63474dd9304` preserves `contrast-color(...)` in computed values when its color depends on `currentcolor`.
- **Retained fix**: Resolve `currentcolor`-dependent `drop-shadow()` colors against the element's used color when serializing resolved filter values.

### [PR #159](https://github.com/geartentomushi/ladybird/pull/159) — Parse and compute CSS hyphenation limits *(Active)*
- **Issue**: Ladybird ignored the CSS `hyphenate-limit-chars` property.
- **Why it existed**: The property was missing from Ladybird's CSS property registry.
- **Fix**: Parse and inherit the word and fragment length limits, resolve integer calculations, and serialize the shortest equivalent value. Automatic hyphenation in layout is separate.

### [PR #167](https://github.com/geartentomushi/ladybird/pull/167) — Expose the `overflow-anchor` CSS property *(Active)*
- **Issue**: Pages could not set or read `overflow-anchor` through CSSOM.
- **Why it existed**: Ladybird did not recognize the property.
- **Fix**: Parse and serialize `auto` and `none` and compute the property without inheriting it by default. This does not implement scroll anchoring itself.

### [PR #182](https://github.com/geartentomushi/ladybird/pull/182) — Paint color fonts with CSS palettes *(Partially superseded)*
- **Issue**: Color glyphs kept their default colors even when the page asked for a different palette.
- **Why it existed**: Ladybird read the CSS palette settings but did not pass them to the font renderer.
- **Upstream**: `6cf2a075cce`, `25fd23d2940`, and `16572efd2d1` select and paint built-in and named color palettes, including author-defined overrides.
- **Retained fix**: Resolve named palettes in cascade-layer and shadow-tree order and invalidate them when layers or calculated palette indices change.

### [PR pending](https://github.com/geartentomushi/ladybird/pulls) — Blend color font palettes with `palette-mix()` *(Active)*
- **Issue**: Pages could select a color-font palette but could not blend palettes or animate between them.
- **Why it existed**: Ladybird did not recognize `palette-mix()` or interpolate palette colors.
- **Fix**: Resolve and blend matching palette entries using the requested color space, and use the same blending when animating `font-palette`.

### [PR #157](https://github.com/geartentomushi/ladybird/pull/157) — Expose `@font-palette-values` rules to scripts *(Fixed upstream)*
- **Issue**: Scripts could not inspect color-font palette definitions through a stylesheet's CSS rules.
- **Why it existed**: Ladybird dropped `@font-palette-values` rules while parsing.
- **Upstream**: `06be18ea9ef` parses the rule and its descriptors and exposes `CSSFontPaletteValuesRule`. The fork's palette mixing and animation remain separate.

### [PR #280](https://github.com/geartentomushi/ladybird/pull/280) — Paint emphasis marks on ruby bases *(Active)*
- **Issue**: Ruby bases lost their text emphasis marks.
- **Why it existed**: Layout and painting ignored marks inside ruby instead of accounting for its readings.
- **Fix**: Place emphasis marks beyond the readings on the same side of each ruby base and include them in the ruby column's layout and paint bounds.
- **Sync follow-up (re-ported)**: Upstream's ruby layout ([`55ff522b43`](https://github.com/LadybirdBrowser/ladybird/commit/55ff522b43)) has no ruby emphasis, so the mark placement was moved onto upstream's ruby columns.

### [PR #279](https://github.com/geartentomushi/ladybird/pull/279) — Stack nested ruby readings *(Active)*
- **Issue**: Inner and outer ruby readings on the same side could overlap.
- **Why it existed**: Outer ruby columns only considered their own annotation levels when placing a reading.
- **Fix**: Carry the inner readings' block-axis bounds through the ruby base and place each outer reading beyond the ones on its side, in horizontal and vertical text.
- **Sync follow-up (re-ported)**: Upstream's multiple annotation levels ([`138e3f1f9f`](https://github.com/LadybirdBrowser/ladybird/commit/138e3f1f9f)) stack the levels of one ruby but not the readings of nested ruby, so the stacking was moved onto upstream's ruby columns.

### [PR #239](https://github.com/geartentomushi/ladybird/pull/239) — Lay out ruby annotations in vertical text *(Active)*
- **Issue**: Ruby annotations appeared inline after their bases in vertical text.
- **Why it existed**: Only horizontal ruby used paired base and annotation columns.
- **Fix**: Use the same pairing and layout in vertical-rl and vertical-lr, with `ruby-position: over` on the right and `under` on the left.
- **Sync follow-up (re-ported)**: Upstream's ruby layout is horizontal only, so vertical placement was moved onto upstream's ruby columns.

### Basic horizontal ruby annotation layout *(Partially superseded; [PR #198](https://github.com/geartentomushi/ladybird/pull/198))*
- **Issue**: Ruby annotations appeared beside the base text rather than above or below it.
- **Why it existed**: The inline layout treated the bases and annotations as one sequence.
- **Fix**: Pair horizontal ruby bases and readings in document order, including individual readings within an explicit annotation container, without counting intervening whitespace. Place annotations on the side selected by `ruby-position`. Share a wide spanning annotation’s excess width among its base columns and add justification opportunities at base boundaries so the bases align with their unannotated counterparts on a justified line.
- **Sync follow-up (trimmed)**: Upstream now inlinifies the descendants of ruby boxes itself, so the fork's own inlinification was dropped for upstream's. The fork only keeps it off in sideways writing modes, which its ruby layout does not support.
- **Upstream**: [`55ff522b43`](https://github.com/LadybirdBrowser/ladybird/commit/55ff522b43), [`8a966c739d`](https://github.com/LadybirdBrowser/ladybird/commit/8a966c739d) and [`138e3f1f9f`](https://github.com/LadybirdBrowser/ladybird/commit/138e3f1f9f) pair bases with readings, place them with `ruby-align` and `ruby-position: over`/`under`, and stack annotation levels. The fork's own ruby formatting context was dropped for them.
- **Retained fix**: On top of upstream's layout, the fork still gives each reading of an annotation container its own client rect, widens paired bases and readings (and a spanning annotation's bases) when a line is justified, lets annotations use the line's free leading on the other side, keeps the wrap opportunity of white space at the end of a base, and parses `ruby-position: inter-character`.

### [PR #283](https://github.com/geartentomushi/ladybird/pull/283) — Center text emphasis marks without letter spacing *(Active)*
- **Issue**: Letter spacing shifted emphasis marks away from the centers of the characters they decorate.
- **Why it existed**: Emphasis painting centered the marks over the character advances including the added spacing.
- **Fix**: Exclude added spacing from the base character's width when centering marks, without moving the text or changing selection geometry.

### [PR #240](https://github.com/geartentomushi/ladybird/pull/240) — Paint emphasis marks in vertical text *(Active)*
- **Issue**: CSS emphasis marks did not paint in vertical or sideways text.
- **Why it existed**: The layout and paint code only placed marks along horizontal lines.
- **Fix**: Reserve space and place marks on the chosen side of the vertical line, preserving mark orientation and sharing the text's shadow layers. Ruby-specific emphasis remains out of scope.

### [PR #285](https://github.com/geartentomushi/ladybird/pull/285) — Include emphasis marks in text-clipped backgrounds *(Active)*
- **Issue**: A background clipped to text did not show through emphasis marks.
- **Why it existed**: The clip mask included the letters and decoration lines, but not the emphasis glyphs.
- **Fix**: Use the same glyph placement for the emphasis marks in the mask as in normal painting, regardless of the marks' color.

### [PR #216](https://github.com/geartentomushi/ladybird/pull/216) — Paint emphasis marks in horizontal text *(Active)*
- **Issue**: Horizontal text did not display CSS emphasis marks even when the properties were present in computed style.
- **Why it existed**: Inline layout and text painting did not use the computed emphasis style, color, or position.
- **Fix**: Center the selected filled, open, or string mark over or under each eligible grapheme, resolve its color against the text's style, and reserve space on the chosen side of the line. Vertical text and interactions with ruby annotations remain out of scope.

### [PR #333](https://github.com/geartentomushi/ladybird/pull/333) — Preserve localized punctuation across inline boundaries *(Active)*
- **Issue**: A Chinese opening quote could change shape when wrapped in an inline element, causing horizontal and vertical `text-spacing-trim-start-001.html` reftests to disagree.
- **Why it existed**: Upstream language-aware shaping enabled the Chinese form in a run of Han characters, but HarfBuzz could not infer the script from a quote in a separate run.
- **Fix**: When a language-tagged run has no script of its own, let it use the preceding inline text's script without joining the runs or carrying the script across a hard break.

### [PR #173](https://github.com/geartentomushi/ladybird/pull/173) — Accept `auto` for `text-emphasis-position` *(Active)*
- **Issue**: The position longhand rejected `auto`, including in Typed OM.
- **Why it existed**: The parser accepted only explicit sides.
- **Fix**: Accept `auto` by itself and preserve it in computed style. Used placement still depends on emphasis mark rendering.

### Support `text-emphasis` and `text-emphasis-color` in CSSOM *(Active; [PR #164](https://github.com/geartentomushi/ladybird/pull/164))*
- **Issue**: Authors could not set or query emphasis color or use the shorthand for mark style and color.
- **Why it existed**: Ladybird did not register the color longhand or expand the shorthand.
- **Fix**: Parse and inherit the color, let the shorthand set both longhands, and resolve the color in computed-style queries. This does not paint marks.

### Support `text-emphasis-style` in CSSOM *(Active; [PR #163](https://github.com/geartentomushi/ladybird/pull/163))*
- **Issue**: Style declarations and computed-style queries did not recognize `text-emphasis-style`.
- **Why it existed**: Ladybird recognized the mark position but not the mark shape, fill, or string.
- **Fix**: Parse and inherit the mark style and compute the default shape from the writing mode. This does not paint marks.

### [PR #110](https://github.com/geartentomushi/ladybird/pull/110) — Match `@font-face` width ranges *(Partially superseded)*
- **Issue**: Variable web fonts declared with a width range could lose to the wrong face or render outside the declared range.
- **Why it existed**: The width descriptor accepted only one value and face matching rounded widths to preset categories.
- **Upstream**: `8b50be012f2` accepts width ranges, and `260a8828f5a` and `242f3389ca3` clamp the requested width axis to the selected face's range.
- **Retained fix**: Match faces by their exact percentage bounds rather than reducing the requested width and face width to preset categories before matching.

### [PR #225](https://github.com/geartentomushi/ladybird/pull/225) — Match `@font-face` oblique angle ranges *(Active)*
- **Issue**: Requests for italic or oblique text could select the wrong web font.
- **Why it existed**: The style descriptor did not accept two angles, and matching did not distinguish between different oblique angles.
- **Fix**: Keep both angle bounds for matching, and prefer ranges that contain the requested angle before searching nearby angles in the appropriate direction.

### Apply per-face font metric overrides *(Partially superseded; PR pending)*
- **Issue**: Fallback fonts with `@font-face` metric overrides used the original font metrics for normal line height, inline layout, and `lh`/`rlh` lengths.
- **Why it existed**: The descriptors were serialized for CSSOM but not carried into the fonts used by style and layout.
- **Upstream**: `52bba4b669c` applies the face's ascent, descent and line-gap overrides and preserves them during compositor replay.
- **Retained fix**: Re-resolve overrides whose calculations depend on the viewport and invalidate the affected face metrics when the viewport changes.

### [PR #265](https://github.com/geartentomushi/ladybird/pull/265) — Preserve font metric overrides during compositor replay *(Fixed upstream)*
- **Issue**: Text using `@font-face` metric overrides could be displaced or clipped when painted.
- **Why it existed**: The compositor recreated the font without its overrides, then added a different ascent from the one that shaping subtracted.
- **Upstream**: `52bba4b669c` carries the ascent, descent, and line-gap overrides through display-list IPC and applies them when recreating the font.

### Report `none` for default generated content *(Active; PR pending)*
- **Issue**: Computed-style reads returned `normal` for `::before` and `::after` when no content was generated, including when a container query stopped matching.
- **Why it existed**: The CSSOM path for pseudo-elements without boxes returned the stored keyword without applying the pseudo-element-specific computed value.
- **Fix**: Expose `none` for `normal` content on `::before` and `::after`; leave authored content and other targets unchanged.

### Reevaluate style queries that read container-relative lengths *(Active; PR pending)*
- **Issue**: A style query such as `style(--length: 50cqi)` could miss a match on first layout or keep a stale match after a resize.
- **Why it existed**: The evaluator resolved the length against a size container but did not mark the element being styled as a size-dependent reader.
- **Fix**: Record the size dependency when a style query compares a container-relative length.

### Exclude SVG `foreignObject` from container size queries *(Fixed upstream)*
- **Issue**: A size query could match the SVG dimensions of a `foreignObject`.
- **Why it existed**: The container eligibility check treated the SVG box as a CSS layout containment box.
- **Upstream**: `a521ef40371` excludes SVG-internal boxes, including `foreignObject`, from size queries and container-unit selection.

### [PR #91](https://github.com/geartentomushi/ladybird/pull/91) — Preserve number spelling and spacing in unregistered style queries *(Partially superseded)*
- **Issue**: Style queries could match distinct unregistered custom-property values such as `100.00` and `100` or `a   b` and `a b`.
- **Why it existed**: The equality check normalized numeric tokens and collapsed whitespace.
- **Upstream**: `ad3675557c0` compares unregistered custom properties by their computed text, including after substitution. [CSS Conditional 5 §6.2](https://drafts.csswg.org/css-conditional-5/#style-container) compares the property's computed value with the query value computed against the same container. [CSS Variables 1 §4.1](https://drafts.csswg.org/css-variables-1/#serializing-custom-props) preserves authored numeric spelling in the computed text after replacing `var()`.
- **Retained behavior**: For container queries against literal values, compare authored tokens, including numeric spelling and internal whitespace. Preserve the authored declaration text for `if()` so that style conditions can also compare the original spelling and spacing (`6f991695e0f`).
- **Sync regression coverage**: `style-query-inherited-spelling.html` now expects an inherited `var()` substitution of `1.0` not to match `1`, as observed in Chrome 159 and Firefox 162. The two literal inheritance assertions are unchanged.
- **Sync regression coverage**: `if-style-query-source-spelling.html` and `style-query-substituted-whitespace.html` keep testing exact matches. The non-matches now follow the computed-text comparison above: `100.00` differs from `100`, and substituting a value preserves its internal whitespace rather than collapsing it. Chrome 159 agrees on the branch results; Firefox 162 agrees on the container-query branches but does not provide comparable `if()` widths. The exact-upstream build already rejects the non-matching branches but also incorrectly rejects the exact `if()` matches; those remain covered by the retained fix.

### [PR #78](https://github.com/geartentomushi/ladybird/pull/78) — Resolve `attr()` against the container in style queries *(Active)*
- **Issue**: A style query that used `attr()` could behave as if the attribute were missing, even after the container's attribute changed.
- **Why it existed**: The style-query evaluator did not receive the container's attributes, and changes to those attributes did not invalidate queries that read them.
- **Fix**: Supply the queried container's attributes during substitution and re-evaluate dependent styles when its attributes change.

### [PR #75](https://github.com/geartentomushi/ladybird/pull/75) — Refresh CSS counter readers when style containment changes *(Active)*
- **Issue**: Toggling style containment can leave counter readers stale, including readers outside a nested scope. A `display: contents` element should not create a counter scope.
- **Why it existed**: Upstream scopes counter increments and assignments, but its invalidation can miss affected readers when the boundary changes.
- **Fix**: Invalidate counter readers through the enclosing scope when containment changes and exclude `display: contents` from counter scope creation.

### [PR #68](https://github.com/geartentomushi/ladybird/pull/68) — Compare unitless zero correctly in container style queries *(Fixed upstream)*
- **Issue**: A style query could match when it compared a plain zero with a zero angle, time, or other incompatible unit.
- **Why it existed**: The comparison treated unitless zero as compatible with every dimension.
- **Upstream**: `2198f9867d4` allows unitless zero to compare with lengths, but not with incompatible dimensions.

### [PR #72](https://github.com/geartentomushi/ladybird/pull/72) — Update canvas fallback focusability after a container resizes *(Active)*
- **Issue**: A canvas fallback element made visible by a size container query could not take focus immediately after the canvas resized.
- **Why it existed**: The focus check could read styles based on the previous container size.
- **Fix**: Bring stale layout up to date before deciding focusability when the element or an ancestor depends on a size container query.

### CSSOM inherited container-query values after sibling layout *(Active; sync follow-up)*
- **Issue**: A retained `getComputedStyle()` object could return an inherited custom property from before a sibling resize changed its size container.
- **Why it existed**: Layout settled the container geometry, but the CSSOM read did not refresh the target's inheritance chain when its own layout node stayed valid.
- **Fix**: Refresh the target style after layout settles container-query inputs, including the normal targeted-style path.

### Flex absolutely positioned safe alignment with an outer containing block *(Active; sync follow-up)*
- **Issue**: A safe-aligned absolutely positioned flex child was forced to the flex container's start edge even when its containing block was an outer positioned ancestor.
- **Why it existed**: The static-position overflow fallback was applied against the flex box before the abspos alignment used the outer containing block.
- **Fix**: Apply the flex static-position fallback only when the flex box itself establishes the child's containing block.

### [PR #59](https://github.com/geartentomushi/ladybird/pull/59) — Honor CSS zoom in container size queries *(Active)*
- **Issue**: A width or height condition could stop matching when CSS zoom magnified the container.
- **Why it existed**: The browser compared a zoomed layout measurement against an unzoomed query length.
- **Fix**: Resolve the entire size query length in CSS pixels, then convert it to the coordinates of the measured container.

### [PR #57](https://github.com/geartentomushi/ladybird/pull/57) — Report current container-driven animations from `getAnimations()` *(Active)*
- **Issue**: A script that resized a query container and immediately called `getAnimations()` could miss animations that should have just started.
- **Why it existed**: The animation lookup applied pending style changes but still used the container's last laid-out size.
- **Fix**: Bring layout up to date before listing animations when the requested styles depend on container size.

### [PR #24](https://github.com/geartentomushi/ladybird/pull/24) — Stop CSSOM `insertRule` / `deleteRule` from rescanning the whole sheet *(Active)*
- **Issue**: Sites that dynamically inject thousands of CSS rules via CSS-in-JS (`sheet.insertRule()` / `deleteRule()`) froze for seconds (quadratic time).
- **Why it existed**: Every single `insertRule` or `deleteRule` call rescanned the entire stylesheet and invalidated all document style caches.
- **Fix**: Tracked whether a mutation affects only held rules and avoided full-sheet rescans and redundant invalidations.
- **Sync follow-up**: Upstream moved rule insertion and removal into Rust (`sheet_input.rs`) without this optimization, so it now lives there.

### [PR #30](https://github.com/geartentomushi/ladybird/pull/30) — Stop CSSOM mutations in linked sheets from walking the sheet *(Active)*
- **Issue**: Mutating rules in `<link rel="stylesheet">` sheets still incurred an O(N) walk per mutation.
- **Why it existed**: Linked stylesheets still triggered a full-sheet walk on CSSOM mutation even after PR #24.
- **Fix**: Extended the fast path to linked stylesheets so plain rule mutations avoid walking the sheet.

### [PR #34](https://github.com/geartentomushi/ladybird/pull/34) — Skip implicit `@scope` walk for top-level CSSOM rule insertions *(Active)*
- **Issue**: Real sites (such as `unisys.com`) still spent excessive time in style compilation after inserting top-level CSSOM rules.
- **Why it existed**: Rule compilation unconditionally walked rules looking for implicit `@scope` dependencies even for top-level rules that cannot reach an implicit scope.
- **Fix**: Threaded `may_reach_implicit_scope` through `StyleEngineInput` / `StyleSheetState` so top-level plain rules skip the implicit scope walk.
- **Sync follow-up**: Upstream moved rule compilation into Rust and walks the whole sheet again, so the Rust compiler now checks only the inserted rule's subtree for a top-level insertion.

### [PR #9](https://github.com/geartentomushi/ladybird/pull/9) — Stop publishing canceled provisional CSS transitions *(Active)*
- **Issue**: Certain pages (such as `koncepthem.se`) crashed during style stabilization when a provisional CSS transition was canceled.
- **Why it existed**: Canceled provisional transitions (including on pseudo-elements) were still published after the transition decision, causing style stabilization to loop or hit an assertion.
- **Fix**: Stopped publishing canceled provisional transitions once the transition decision is made and added crash tests for both elements and pseudo-elements.

### Keep starting-style reads on the current style pass *(Fixed upstream)*
- **Issue**: Shopify could crash while a descendant resolved its starting style.
- **Why it existed**: An ancestor's animation queued a derived custom-property input during installation. The starting-style read treated that input as an outstanding prerequisite, even though it belongs to the next style pass.
- **Upstream**: `fa5305f91ac` lets starting-style demands read past the ancestor's install-time input while still checking unrelated pending work.

### [PR #39](https://github.com/geartentomushi/ladybird/pull/39) — Reduce selector checks on Rakuten *(Active)*
- **Issue**: Rakuten took noticeably longer to load in Ladybird.
- **Why it existed**: As the page added or removed elements, Ladybird checked thousands of CSS `:has()` conditions, including many the change could not affect.
- **Fix**: Use features such as the changed elements' classes to narrow the checks, and still scan all conditions when needed.

### [PR #52](https://github.com/geartentomushi/ladybird/pull/52) — Keep the requested behavior of root-element scrolls *(Active)*
- **Issue**: On pages that set `scroll-behavior: smooth` on `html` (common through CSS frameworks), a script calling `document.documentElement.scroll({ top: 0, behavior: "instant" })`, `scrollTo` or `scrollBy` got a slow smooth scroll instead, so code that read the scroll position right after (for example, scroll restoration or "jump to section" logic) saw the old position.
- **Why it existed**: A scroll of the root element is performed as a scroll of the window. Ladybird passed the window only the x and y coordinates, as the spec text says, which drops the `behavior` option, so the page's `scroll-behavior` decided the behavior instead. Chrome and Firefox keep the requested behavior.
- **Fix**: The root element (and the quirks-mode body) now passes the requested behavior to the window's scroll. A window scroll to the current position also no longer returns early while a smooth scroll is still running, so an instant reset stops it.

---

## Loading, Compatibility & Web APIs

### [PR #356](https://github.com/geartentomushi/ladybird/pull/356) — Read stream bodies without recursing per chunk *(Active)*
- **Issue**: Reading a stream body made of many small chunks, such as `new Response(stream).text()` on 40,000 empty chunks, crashed the page (WPT `/fetch/api/response/many-empty-chunks-crash.html`).
- **Why it existed**: Reading all bytes went one level deeper on the stack for every chunk already queued. The spec warns about this, and the stack was always close to its limit; the Dec 21 upstream sync made each level slightly larger, which pushed it over.
- **Fix**: Read the next chunk in a loop instead of recursing, so stack use no longer grows with the chunk count.

### [PR #306](https://github.com/geartentomushi/ladybird/pull/306) — Resolve empty password and federated credential lookups with null *(Active)*
- **Issue**: Login pages such as Facebook and Instagram got an internal error when asking for saved credentials.
- **Why it existed**: Ladybird treated password and federated credential lookups as unimplemented, even when no credentials were stored.
- **Fix**: Return `null` for valid empty lookups so sites can fall back to their login forms. WebAuthn is unchanged.

### [PR #303](https://github.com/geartentomushi/ladybird/pull/303) — Keep in-flight document fetches alive when a navigation starts *(Active)*
- **Issue**: Starting a navigation (including `navigation.navigate()` across Document-Isolation-Policy contexts or to a 204/205 response) canceled in-flight `fetch()` requests from the current document before the navigation committed, causing WPT `/html/document-isolation-policy/navigate-across-policies.tentative.https.html` to time out.
- **Why it existed**: After the Dec 7 upstream sync moved navigation starts to the Hub, `LocalNavigable::run_navigation_unload_check()` queued `Document::abort_a_document_and_its_descendants()` fast enough to abort `fetch()` calls issued right after `navigation.navigate()` before the new document even committed or unloaded the old one.
- **Fix**: Keep in-flight document fetches alive during the navigation-start abort (`AbortFetches::No`, matching Chrome/WebKit and WHATWG HTML #4489) while still stopping the ongoing navigation response body and aborting fetches when the document is actually destroyed during unload.

### [PR #304](https://github.com/geartentomushi/ladybird/pull/304) — Cover fetches and parser cleanup during navigation *(Active)*
- **Issue**: A fetch started just after setting `top.location` could be canceled before the replacement page arrived, breaking redirect analytics and timing out a sandbox navigation test.
- **Why it existed**: Passing `beforeunload` stopped the old page's parser and canceled its fetches, even though the navigation had not committed.
- **Coverage**: PR #303 landed the engine fix. This PR adds regression tests for fetches surviving until navigation commits, the old page resuming rendering after a 204 response, and `document.open()` completing without waiting for a discarded script.

### [PR #299](https://github.com/geartentomushi/ladybird/pull/299) — Keep capture device details hidden in fresh iframes *(Partially superseded)*
- **Issue**: A same-origin iframe could see camera and microphone details before it had captured anything.
- **Why it existed**: The existing-grant shortcut for sites such as Meet also applied to same-origin frames.
- **Upstream**: `ae512ad94f5` exposes microphone details after video capture when microphone permission is granted.
- **Fix**: Limit the pre-capture shortcut to the top-level page, and mark the conflicting post-capture WPT assertion as a known nightly failure.

### [PR #301](https://github.com/geartentomushi/ladybird/pull/301) — Report the correct TLS start on reused HTTPS connections *(Active)*
- **Issue**: Same-site HTTPS iframe navigations opened a new connection and reported a fresh TLS start instead of the fetch start.
- **Why it existed**: The Dec 7 sync moved navigation fetches to the Hub. Each navigation got a fresh RequestServer client with its own connection pool.
- **Fix**: Let iframe navigations reuse the most recent RequestServer client for the same network partition in their top-level document. Keep top-level navigations and local-file documents on separate clients. Report fetch start when TLS is reused and zero when no TLS is used.
- **Known flake**: The `secure-connection-start-non-zero.https.html` WPT still occasionally reports zero on a fresh HTTPS connection, as it did before the Dec 7 sync.

### Reject local WebRTC SDP without a generated description
- **Issue**: Setting a foreign offer or answer before generating one on the connection returned a backend `OperationError` instead of `InvalidModificationError`.
- **Fix**: Reject nonempty local SDP when there is no generated description of that type to apply. This keeps upstream's support for modifications to a generated description.

### Clear the Hub's initial about:blank state on `document.open()`
- **Issue**: A same-origin navigation could reuse the initial window after `document.open()` reset its document.
- **Fix**: Notify the Hub when the active initial document is opened, so subsequent navigation uses the updated state when deciding whether to reuse the window.

### [PR #292](https://github.com/geartentomushi/ladybird/pull/292) — Exclude scrollbars from IntersectionObserver root bounds *(Active)*
- **Issue**: With classic (space-taking) scrollbars, IntersectionObserver reported root bounds 15px too wide or tall, so 12 WPT files in `/intersection-observer/` failed in the nightly.
- **Why it existed**: The viewport root used the full window size including the scrollbar, and an element root always used its border box instead of the padding area inside its scrollbars.
- **Fix**: Use the visible area without scrollbars for the viewport root, and the padding area minus scrollbars for element roots that clip their content; tables with `overflow: scroll` keep their border box, as the CSS tables spec says.

### [PR #250](https://github.com/geartentomushi/ladybird/pull/250) — Expose mutable `ViewTransition.types` (`ViewTransitionTypeSet`) *(Active)*
- **Issue**: Scripts using View Transitions Level 2 could not read or mutate `transition.types` because `ViewTransitionTypeSet` and `ViewTransition.types` were missing, and calling `document.startViewTransition()` on an idle or detached document could hang without settling.
- **Why it existed**: `ViewTransition` did not expose a `types` `setlike<DOMString>` object, and `Document::start_view_transition()` neither requested a rendering update for pending transition operations nor skipped transitions on non-fully-active documents.
- **Fix**: Added the `ViewTransitionTypeSet` WebIDL `setlike<DOMString>` interface with per-wrapper-world cached `JS::Set` synchronization, exposed `[SameObject] readonly attribute ViewTransitionTypeSet types` on `ViewTransition`, and made `Document::start_view_transition()` skip non-fully-active documents and schedule a rendering update for active transitions.

### [PR #142](https://github.com/geartentomushi/ladybird/pull/142) — Avoid crashing when a nested navigation starts during focus reset *(Active)*
- **Issue**: Pages where a failing `navigation` intercept handler resets focus and a `blur` listener starts another intercepted navigation crashed `WebContent` on `VERIFY(event == m_ongoing_navigate_event)` (reproduced by WPT `/css/css-navigation/tentative/navigation-source-nested-navigation.html`).
- **Why it existed**: `Navigation::process_navigate_event_handler_failure` called `event->finish(false)` before clearing `m_ongoing_navigate_event`, and then ran `abort_a_navigate_event`, which unconditionally cleared `m_ongoing_navigate_event`, rejected `m_ongoing_api_method_tracker`, and rejected/cleared `m_transition` — clobbering the newly started nested navigation's state. The success path similarly resolved and cleared `m_transition` without checking whether a nested navigation had replaced it.
- **Fix**: Cleared `m_ongoing_navigate_event`, settled the failed navigation's API method tracker, and captured its `NavigationTransition` before `event->finish(false)`, and made `abort_a_navigate_event` and the commit success steps settle only their own navigation's `m_ongoing_navigate_event`, tracker, and `m_transition`.

### PR #TBD — Implement `scheduler.postTask` *(Active)*
- **Issue**: Pages and workers could not schedule JavaScript work with `scheduler.postTask`.
- **Why it existed**: LibWeb did not expose the Prioritized Task Scheduling API.
- **Fix**: Added delayed, prioritized, and abortable tasks in windows and workers, including priority changes through `TaskController`.

### PR #TBD — Implement `scheduler.yield()` *(Active)*
- **Issue**: Scripts could schedule tasks but could not yield back to the event loop without losing their scheduling priority or abort signal.
- **Why it existed**: LibWeb did not expose the continuation part of the Prioritized Task Scheduling API.
- **Fix**: Added prioritized, abortable continuations and propagated scheduling state through promise callbacks and microtasks.

### PR #TBD — Preserve scheduler task priority across rendering *(Active)*
- **Issue**: A rendering opportunity could cause a lower-priority scheduler task to run ahead of a higher-priority posted task or continuation.
- **Why it existed**: When rendering blocked the highest-priority scheduler task, selection fell back to a lower-priority task in front of rendering.
- **Fix**: Run the intervening rendering task first when it can run, so the scheduler tasks can then run in priority order.

### Honor the `Clear-Site-Data` response header *(Active; [PR #127](https://github.com/geartentomushi/ladybird/pull/127))*
- **Issue**: Sites could not use a response header to reset stored data, and service workers could continue controlling pages after a site requested a reset.
- **Why it existed**: Ladybird did not process `Clear-Site-Data` on network responses.
- **Fix**: Clear the requested origin's HTTP cache and storage, unregister its service workers immediately, abort in-progress service worker registrations, and clear cookies for the response site's registered domain in the request's cookie partition.
- **Limitations**: `executionContexts` is not implemented. Ladybird has no client-hints, prefetch, or prerender cache to clear. The Hub clears IndexedDB, service worker registrations, and shared CacheStorage for the affected partition; HTTP memory caches in worker agents are not yet cleared. The response proceeds after five seconds if an affected renderer has not acknowledged clearing.

### Skip speculative fetches for lazy images *(Active)*
- **Issue**: Berkeley's homepage fetched an offscreen 43 MiB image before it was needed, delaying other resources.
- **Why it existed**: The speculative HTML parser fetched image URLs even when the element used `loading="lazy"`.
- **Fix**: The speculative scanner skips lazy images and lets the normal image-loading algorithm decide when to fetch them.

### Keep ruby annotations inside paragraphs *(Active; [PR #203](https://github.com/geartentomushi/ladybird/pull/203))*
- **Issue**: A `<ruby>` element inside a paragraph pushed itself and the following text outside the paragraph.
- **Why it existed**: The HTML parser incorrectly closed open paragraphs when it encountered a `<ruby>` start tag.
- **Fix**: Handle `<ruby>` using the standard in-body start-tag rule, which leaves the paragraph open.

### [PR #10](https://github.com/geartentomushi/ladybird/pull/10) — Expose `Navigator.userAgentData` and User-Agent Client Hints *(Active)*
- **Issue**: Sites reading `navigator.userAgentData` or `Sec-CH-UA*` headers received `undefined` / missing headers.
- **Why it existed**: Ladybird did not implement the User-Agent Client Hints JS API or request headers.
- **Fix**: Added `NavigatorUAData` in `LibWeb` and `Sec-CH-UA` header generation in `LibFetch` (respecting user-agent presets).

### [PR #13](https://github.com/geartentomushi/ladybird/pull/13) — Apply completed preload when `<link>` is promoted to stylesheet *(Active)*
- **Issue**: Sites using the common async CSS pattern (`<link rel="preload" as="style" onload="this.rel='stylesheet'">`) failed to apply the stylesheet once the preload finished.
- **Why it existed**: Promoting a `<link>` element whose preload had already completed did not apply the preloaded response as a stylesheet (or keep `@import`s render-blocking while loading).
- **Fix**: Applied completed stylesheet preloads on `rel` promotion while preserving async behavior outside script and render-blocking behavior during imports.
- **Sync follow-up**: Upstream moved the map of preloaded resources and link fetching to Rust, so the promotion check now reads the preload from the Rust map.

### [PR #37](https://github.com/geartentomushi/ladybird/pull/37) — Do not delay ancestor `load` for post-load iframe images *(Active)*
- **Issue**: Pages with iframes that started loading images *after* the document finished loading stalled the parent document's `load` event.
- **Why it existed**: Newly started image requests inside an already-loaded iframe still incremented the ancestor's load-delay counter.
- **Fix**: Stopped post-load iframe image fetches from delaying ancestor document load events.

### [PR #80](https://github.com/geartentomushi/ladybird/pull/80) — Do not hang the page load when an iframe is reloaded during its navigation *(Active)*
- **Issue**: A page whose iframe called `location.reload()` or `navigation.reload()` before the iframe finished loading (for example a hidden `loading="lazy"` iframe, as in WPT `iframe-loading-lazy-reload-location-reload.html`) could stay in `readyState` "interactive" and never fire its `load` event. The lazy iframe could also stay on `about:blank` instead of loading its `src`.
- **Why it existed**: The iframe marks itself as delaying the parent's `load` event when a navigation starts. Three timings of the reload left that mark set: a reload that cancels the navigation never cleared it; a navigation that starts while the reload is applied was dropped without clearing it; and a reload that started before a newer navigation still reloaded the old document, which could cancel the newer navigation's response so it never finished.
- **Fix**: The mark is cleared once a reload or traversal that cancelled the navigation has finished; a navigation that starts while a reload is applied now waits for the reload and then loads (matching Chrome, Firefox and Safari on the WPT test); and a reload no longer reloads an iframe that a newer navigation is loading.

---

## Testing, Tooling & Linters

### [PR #351](https://github.com/geartentomushi/ladybird/pull/351) — Stop flagging the nightly controlled-iframe postMessage failure *(Active)*
- **Issue**: The nightly reported "Verify frame does not get all messages if not setting event listener early" as a new failure.
- **Why it existed**: Since the upstream sync, `clients.get()` waits until the page it names is ready, as the spec requires (upstream 1b1e4481f90). The test's service worker waits for that before it lets the page load, so the frame never loads and the test times out. Chrome fails the same way. The old pass was luck: no message ever reached the frame, which this subtest happened to accept.
- **Fix**: Exclude only this known subtest failure from nightly regression reports. The test still runs, and browser behavior is unchanged.

### [PR #350](https://github.com/geartentomushi/ladybird/pull/350) — Stop flagging the nightly eye-gaze permission failure *(Active)*
- **Issue**: The nightly reported the eye-gaze `applyConstraints()` test as a regression.
- **Why it existed**: The headless test has no camera grant, so `getUserMedia()` fails before the test reaches its constraint checks. The test passed in run 50023844450 but failed on the same browser commit in run 49971178898.
- **Fix**: Exclude only this known subtest failure from nightly regression reports. The test still runs, and browser permissions are unchanged.

### PR: TBD — Stop flagging five tentative image role failures *(Active)*
- **Issue**: The nightly reported five regressions for unnamed images without a source.
- **Why it existed**: Upstream deliberately gives images without alternative text the image role, as Chrome and Firefox do in these cases. The tentative test expects a different role while the [HTML-AAM proposal](https://github.com/w3c/aria/pull/2221) is still open.
- **Fix**: Exclude only these five known failures from nightly regression reports without changing browser behavior or skipping the tests.

### PR: TBD — Keep visible WebDriver targets in place when typing *(Active)*
- **Issue**: WebDriver moved the page when typing into a field that was already visible.
- **Why it existed**: Element Send Keys scrolled to its target without checking whether it was already in view.
- **Fix**: Scroll only when the target is not in view, as the WebDriver specification requires.

### [PR #256](https://github.com/geartentomushi/ladybird/pull/256) — Wait for the history test page's input handlers *(Active)*
- **Issue**: The browser history traversal test sometimes timed out after sending Back.
- **Why it existed**: The test could send both Back presses before the page installed the handler meant to cancel the first one.
- **Fix**: Wait for the test page to report that its handlers are installed before exercising Back with the keyboard or mouse.

### Compare against the previous fork nightly *(Active)*
- **Issue**: Nightly comparisons kept using the first baseline, and WPT regression candidates could not rerun on its browser.
- **Why it existed**: Baseline lookup excluded completed nightlies that reported regressions, and the old baseline no longer had a retained browser runtime.
- **Fix**: Compare with the latest earlier nightly whose test suites completed and that retains both the summary and browser runtime, regardless of whether it reported regressions.

### [PR #297](https://github.com/geartentomushi/ladybird/pull/297) — Use the PipeWire-enabled image for fork nightlies *(Active)*
- **Issue**: The fork nightly needed PipeWire for CameraServer.
- **Fix**: Use the same PipeWire-enabled CI image for the nightly build and its runtime consumers.

### [PR #261](https://github.com/geartentomushi/ladybird/pull/261) — Keep Rust crash tests out of the system core dump collector *(Active)*
- **Issue**: The Rust crash test waited for the system core dump collector after an intentional crash.
- **Why it existed**: The test overrode CI's one-byte core limit with zero, which Linux ignores for piped core dumps.
- **Fix**: Use the one-byte limit in the Linux test child so the kernel skips the system collector but Ladybird still writes its own crash report.

### Confirm fork nightly WPT regressions on rerun *(Active)*
- **Issue**: A nightly flagged 44 WPT regressions that did not reliably reproduce.
- **Why it existed**: Comparing one run per browser confused browser regressions with flaky tests and shard-dependent failures.
- **Fix**: Rerun flagged tests in isolation on the same WPT revision, pairing with the previous nightly's runtime when retained. Only reproduced regressions count; other findings and their rerun statuses remain in `regressions.json`. Manual nightly dispatch can seed a clearly marked file-level WPT failure to verify the gate without modifying baseline data.

### [PR #47](https://github.com/geartentomushi/ladybird/pull/47) — Check that scoped WebDriver headers preserve User-Agent Client Hints *(Active)*
- **Issue**: The WebDriver BiDi test failed when a request with a custom `User-Agent` still sent the browser's default User-Agent Client Hints.
- **Why it existed**: The test expected `network.setExtraHeaders` to remove the hints, but the command only sets the named headers. The upstream sync restored header processing that leaves the other headers unchanged.
- **Fix**: Check that the three default hints are present before the override and that their values stay the same afterward. Keep verifying the custom `User-Agent` and scope header in both tabs and the child frame.

### [PR #42](https://github.com/geartentomushi/ladybird/pull/42) — Fix hosted CTest cleanup and view-source synchronization *(Active)*
- **Issue**: Hosted Linux CTest could fail while removing a directory containing a directory symlink, and the view-source regression test could race when fragment JavaScript ran before the source tab finished loading.
- **Why it existed**: Recursive FileSystem::remove() followed symlinks reported as directories and then passed the symlink to rmdir(). The view-source test treated the source tab's URL becoming about:srcdoc as proof that loading had finished, although document activation and session-history setup could still be pending.
- **Fix**: Recursive removal now removes directory links without touching their targets, with a regression test to check this. The view-source test now waits for the source tab's load-finished callback before running the JavaScript.

### [PR #4](https://github.com/geartentomushi/ladybird/pull/4) — Add top-100 real-site smoke harness and fix-batch gate *(Active)*
- **Issue**: No automated way to verify that Ladybird fixes don't regress real-world websites.
- **Why it existed**: Upstream only had unit/WPT tests, not a before/after live top-sites harness.
- **Fix**: Added the `Meta/SiteSmoke` harness and before/after comparison gate.

### [PR #6](https://github.com/geartentomushi/ladybird/pull/6) — Flag large body element count drops in SiteSmoke compare *(Active)*
- **Issue**: Site regressions that left a page mostly blank could slip past crash-only checks.
- **Why it existed**: SiteSmoke initially did not treat sharp drops in rendered DOM body elements as a regression signal.
- **Fix**: Flagged large body element count drops in the SiteSmoke comparison report.

### [PR #8](https://github.com/geartentomushi/ladybird/pull/8) — Confirm site regressions against paired baseline runs *(Active)*
- **Issue**: Live-web flakiness caused false-positive SiteSmoke regressions.
- **Why it existed**: Single-shot runs couldn't distinguish real regressions from transient network or ad-script variance.
- **Fix**: Added paired baseline/candidate re-runs to confirm genuine regressions.

### [PR #19](https://github.com/geartentomushi/ladybird/pull/19) — Expand SiteSmoke to top 500 sites and add Chrome reference run *(Active)*
- **Issue**: Needed broader real-site coverage and a ground-truth rendering reference.
- **Why it existed**: Top-100 missed long-tail compatibility issues, and had no Chrome comparison baseline.
- **Fix**: Expanded the SiteSmoke corpus to 500 sites and added Chrome reference run support.

### [PR #29](https://github.com/geartentomushi/ladybird/pull/29) — Reject SiteSmoke pairs that share Ladybird libraries *(Active)*
- **Issue**: Comparing a copied `Build/release` directory against a new build silently loaded the new build's shared libraries via absolute `RUNPATH`, invalidating before/after results.
- **Why it existed**: Copied binaries retained `RUNPATH` entries pointing back to the active build directory.
- **Fix**: Made SiteSmoke inspect `ldd` and reject any baseline/candidate pair that shares `liblagom-*.so` paths.

### [PR #20](https://github.com/geartentomushi/ladybird/pull/20) — Refresh `LibWeb` realm mention baselines *(Active)*
- **Issue**: The `check_libweb_realm_mentions.py` linter failed after fork `LibWeb` additions.
- **Why it existed**: Adding `NavigatorUAData` changed the expected realm-mention count/allowlist.
- **Fix**: Updated the realm-mention linter allowlist (and re-synced counts with upstream during the sync).

### [PR #44](https://github.com/geartentomushi/ladybird/pull/44) — Fix nightly runtime packaging in Linux CI *(Active)*
- **Issue**: The nightly built Ladybird but failed to package it, so WPT, test262, and the top-sites checks did not run.
- **Why it existed**: The install step used the host runner's workspace path, but packaging looked in the container's workspace. The nightly also expected executable names that did not match the installed Linux files.
- **Fix**: Install into the container's workspace and use the actual Linux executable names, `ladybird` and `ladybird-driver`, in packaging and the compatibility jobs.

### [PR #60](https://github.com/geartentomushi/ladybird/pull/60) — Catch up on missed fork nightlies *(Active)*
- **Issue**: GitHub did not start the fork's 2026-12-02 nightly at 03:17 UTC, so it had to be started manually.
- **Why it existed**: No scheduled run was created even though the workflow was active and present on `master`. GitHub has not exposed why the event did not fire.
- **Fix**: After a 30-minute grace period, `Fork Nightly Catch-up` looks for a nightly run for the latest slot and starts one if missing. The check runs hourly when GitHub emits schedule events, on pushes to `master`, and on manual dispatch. If GitHub stops emitting all schedule events, catch-up still needs a push or manual dispatch to run.

### [PR #138](https://github.com/geartentomushi/ladybird/pull/138) — Fix FFmpeg header download fallback and cache in Linux CI *(Active)*
- **Issue**: Fork Linux CI failed during CMake configure whenever `ffmpeg.org` returned a transient SSL connect error while downloading system FFmpeg header archives.
- **Why it existed**: `download_file_multisource` passed `EXPECTED_HASH` to `file(DOWNLOAD ...)`, which caused CMake to emit a configure-failing error on a failed download even when the `web.archive.org` fallback succeeded. In addition, `Build/caches/FFmpegHeaders` was not cached in GitHub Actions, so every Linux CI run re-downloaded all three archives.
- **Fix**: Verify the SHA-256 with `file(SHA256 ...)` after `file(DOWNLOAD ...)` succeeds so fallback URLs work cleanly, and cache `Build/caches/FFmpegHeaders` in `.github/actions/build/action.yml` keyed on `Meta/CMake/system_ffmpeg_headers.cmake`.

### [PR #149](https://github.com/geartentomushi/ladybird/pull/149) — Give a service worker's `fetch(event.request)` of a navigation an opaque redirect *(Fixed upstream)*
- **Issue**: When a service worker passed a navigation's request on with `fetch(event.request)` and the server answered with a redirect, the worker got a `basic` response instead of the `opaqueredirect` response Chrome, Firefox and WPT expect, so it could not hand the redirect back for the navigation to follow.
- **Why it existed**: The request keeps its `navigate` mode, and Ladybird took every `navigate`-mode fetch for the navigation itself, taking the redirect over for the browser instead of handing the script an opaque redirect.
- **Upstream**: `1b1e4481f90` limits manual redirect processing to the caller doing the navigation and returns an opaque-redirect response for `fetch(event.request)`, with coverage in `service-worker-refetched-navigation-redirect.html`.
