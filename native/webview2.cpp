#include "bridge.h"
#include "desktop_preview.h"
#include "graphics.h"
#include "page_input.h"
#include "preview_moves.h"
#include "snapshot.h"
#include "texture_preview.h"
#include "viewport_offers.h"
#include <DispatcherQueue.h>
#include <WebView2.h>
#include <chrono>
#include <filesystem>
#include <fstream>
#include <functional>
#include <future>
#include <map>
#include <memory>
#include <thread>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <winrt/Windows.Data.Json.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Graphics.Capture.h>
#include <winrt/Windows.Graphics.DirectX.Direct3D11.h>
#include <winrt/Windows.System.h>
#include <winrt/Windows.UI.Composition.h>
#include <wrl.h>

using namespace winrt;
using namespace winrt::Windows::Graphics::Capture;
using namespace winrt::Windows::Graphics::DirectX;
using namespace winrt::Windows::UI::Composition;
using Microsoft::WRL::Callback;
namespace fs = std::filesystem;
namespace {
using Clock = std::chrono::steady_clock;
using namespace std::chrono_literals;
constexpr UINT frame_message = WM_APP + 45, command_message = WM_APP + 46;
HWND host = nullptr;
Compositor compositor{nullptr};
ComPtr<ICoreWebView2Environment3> environment;
ComPtr<IWICImagingFactory> imaging;
fs::path profile;
ViewportOffers offers;
PreviewMoves placements;
constexpr UINT move_message = WM_APP + 47;
uint64_t next_generation = 0;
struct Page;
std::map<uint64_t, std::shared_ptr<Page>> pages;
std::string problem() {
  try {
    throw;
  } catch (const hresult_error &e) {
    return to_string(e.message()) + " (" + std::to_string(e.code().value) + ")";
  } catch (const std::exception &e) {
    return e.what();
  } catch (...) {
    return "Unknown WebView2 failure";
  }
}

struct Page : std::enable_shared_from_this<Page> {
  const std::string name;
  std::unique_ptr<Graphics> gpu;
  std::optional<FrozenFrame> frozen;
  Clock::time_point next_backup{};
  bool browser_thumbnail_requested = false, frozen_unavailable = false;
  const uint64_t id;
  uint64_t generation = 0, frames = 0, revision = 0;
  unsigned w, h, fps, retries = 0;
  OutputSizes committed;
  bool offered = false;
  uint64_t browser_frames = 0;
  bool holding = false;
  double scale;
  std::wstring url, js;
  bool stopped = false, paused = false, pending = false, pixel = false,
       loaded = false, document_started = false;
  bool needs_paint_fence = false, fence_inflight = false;
  // The composition visual initially contains only the transparent host. Never
  // let that surface become the permanent image of a source started paused.
  bool awaiting_initial_paint = false, published_document = false;
  bool snapshot_inflight = false, have_capture = false, recovering = false,
       failed = false;
  Clock::time_point deadline{}, capture_start{}, next_snapshot{}, retry_at{};
  std::string error;
  ContainerVisual visual{nullptr};
  CompositionVisualSurface display_surface{nullptr};
  DesktopPreview display;
  PreviewSurface stream_display;
  intptr_t display_hwnd = 0;
  OutputView selected = OutputView::Browser;
  Direct3D11CaptureFramePool pool{nullptr};
  GraphicsCaptureSession session{nullptr};
  Direct3D11::IDirect3DDevice device{nullptr};
  ComPtr<ICoreWebView2CompositionController> composition;
  ComPtr<ICoreWebView2Controller> controller;
  ComPtr<ICoreWebView2> web;
  event_token frame_token{};
  std::vector<uint8_t> pixels;
  SnapshotScale snapshot_scale = SnapshotScale::unknown;
#ifdef URL2SPOUT_VERIFY
  bool injected = false;
  ComPtr<IStream> verification_wide_png;
#endif
  Page(uint64_t key, const Options &o)
      : name(o.name), gpu(std::make_unique<Graphics>(name)), id(key),
        w(o.sizes.browser_w), h(o.sizes.browser_h), fps(o.fps),
        committed(o.sizes), scale(o.scale), url(to_hstring(o.url)),
        js(to_hstring(o.style_script)), pixel(o.pixel != 0) {}
  void open() {
    auto weak = weak_from_this();
    check_hresult(environment->CreateCoreWebView2CompositionController(
        host,
        Callback<
            ICoreWebView2CreateCoreWebView2CompositionControllerCompletedHandler>(
            [weak](HRESULT hr,
                   ICoreWebView2CompositionController *c) -> HRESULT {
              if (auto self = weak.lock(); self && !self->stopped) {
                try {
                  check_hresult(hr);
                  self->composition = c;
                  ComPtr<ICoreWebView2Controller> ctrl;
                  check_hresult(c->QueryInterface(IID_PPV_ARGS(&ctrl)));
                  self->connect(ctrl.Get());
                } catch (...) {
                  self->fail(problem());
                }
              }
              return S_OK;
            })
            .Get()));
  }
  void fail(std::string why) {
    failed = true;
    error = std::move(why);
  }
  void connect(ICoreWebView2Controller *c) {
    controller = c;
    check_hresult(controller->get_CoreWebView2(&web));
    ComPtr<ICoreWebView2Controller2> transparent;
    check_hresult(controller.As(&transparent));
    check_hresult(transparent->put_DefaultBackgroundColor({0, 0, 0, 0}));
    ComPtr<ICoreWebView2Controller3> sized;
    check_hresult(controller.As(&sized));
    check_hresult(sized->put_ShouldDetectMonitorScaleChanges(FALSE));
    check_hresult(
        sized->put_BoundsMode(COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS));
    visual = compositor.CreateContainerVisual();
    check_hresult(composition->put_RootVisualTarget(get_unknown(visual)));
    set_bounds();
    check_hresult(controller->put_IsVisible(TRUE));
    auto weak = weak_from_this();
    EventRegistrationToken token{};
    check_hresult(web->add_NewWindowRequested(
        Callback<ICoreWebView2NewWindowRequestedEventHandler>(
            [](ICoreWebView2 *, ICoreWebView2NewWindowRequestedEventArgs *args)
                -> HRESULT { return args->put_Handled(TRUE); })
            .Get(),
        &token));
    check_hresult(web->add_NavigationStarting(
        Callback<ICoreWebView2NavigationStartingEventHandler>(
            [weak](ICoreWebView2 *,
                   ICoreWebView2NavigationStartingEventArgs *) -> HRESULT {
              if (auto self = weak.lock()) {
                self->loaded = false;
                self->needs_paint_fence = self->fence_inflight = false;
                ++self->revision;
                self->pending = false;
                if (self->paused && !self->published_document &&
                    !self->awaiting_initial_paint) {
                  self->awaiting_initial_paint = true;
                  self->stop_capture();
                }
              }
              return S_OK;
            })
            .Get(),
        &token));
    // Ordinary sources can publish progressively once their first response
    // commits, even if a subresource postpones the load event indefinitely.
    check_hresult(web->add_ContentLoading(
        Callback<ICoreWebView2ContentLoadingEventHandler>(
            [weak](ICoreWebView2 *, ICoreWebView2ContentLoadingEventArgs *) -> HRESULT {
              if (auto self = weak.lock(); self && !self->document_started) {
                self->document_started = true;
                self->pending = false;
              }
              return S_OK;
            }).Get(), &token));
    check_hresult(web->add_NavigationCompleted(
        Callback<ICoreWebView2NavigationCompletedEventHandler>(
            [weak](ICoreWebView2 *,
                   ICoreWebView2NavigationCompletedEventArgs *args) -> HRESULT {
              if (auto self = weak.lock(); self && !self->stopped) {
                BOOL ok = FALSE;
                args->get_IsSuccess(&ok);
                if (ok) {
                  self->failed = false;
                  self->error.clear();
                  self->loaded = true;
                  if (!self->published_document)
                    self->pending = false;
                  self->capture_start = Clock::now();
                  self->web->ExecuteScript(self->js.c_str(), nullptr);
                  ComPtr<ICoreWebView2NavigationCompletedEventArgs2> a;
                  int status = 0;
                  if (SUCCEEDED(args->QueryInterface(IID_PPV_ARGS(&a))) &&
                      SUCCEEDED(a->get_HttpStatusCode(&status)) &&
                      status >= 400)
                    self->fail("Page returned HTTP " + std::to_string(status));
                } else {
                  COREWEBVIEW2_WEB_ERROR_STATUS code{};
                  args->get_WebErrorStatus(&code);
                  self->fail("Page load failed (" + std::to_string(code) + ")");
                }
              }
              return S_OK;
            })
            .Get(),
        &token));
    check_hresult(web->add_ProcessFailed(
        Callback<ICoreWebView2ProcessFailedEventHandler>(
            [weak](ICoreWebView2 *,
                   ICoreWebView2ProcessFailedEventArgs *args) -> HRESULT {
              if (auto self = weak.lock()) {
                COREWEBVIEW2_PROCESS_FAILED_KIND kind{};
                args->get_ProcessFailedKind(&kind);
                if (kind ==
                        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED ||
                    kind ==
                        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED) {
                  self->fail(
                      "WebView2 process exited. Stop and restart this source.");
                }
              }
              return S_OK;
            })
            .Get(),
        &token));
    start_capture();
    check_hresult(web->Navigate(url.c_str()));
  }
  void interval() {
    // On older capture implementations, publication is still paced locally.
    if (session.try_as<IGraphicsCaptureSession5>())
      session.MinUpdateInterval(
          winrt::Windows::Foundation::TimeSpan{10000000 / (fps * 2)});
    deadline = {};
  }
  void start_capture() {
    if ((holding && offered && display.attached()) || awaiting_initial_paint)
      return;
    have_capture = false;
    capture_start = Clock::now();
    if (pixel)
      return;
    try {
#ifdef URL2SPOUT_VERIFY
      if (GetEnvironmentVariableW(L"URL2SPOUT_TEST_CAPTURE_UNAVAILABLE",
                                  nullptr, 0))
        throw std::runtime_error("Injected capture failure");
#endif
      ComPtr<IDXGIDevice> dxgi;
      check_hresult(gpu->capture_device()->QueryInterface(IID_PPV_ARGS(&dxgi)));
      check_hresult(CreateDirect3D11DeviceFromDXGIDevice(
          dxgi.Get(), reinterpret_cast<IInspectable **>(put_abi(device))));
      auto item = GraphicsCaptureItem::CreateFromVisual(visual);
      pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
          device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2,
          {int(w), int(h)});
      generation = ++next_generation;
      frame_token = pool.FrameArrived(
          [key = id, version = generation](auto const &, auto const &) {
            PostMessageW(host, frame_message, key, version);
          });
      session = pool.CreateCaptureSession(item);
      if (session.try_as<IGraphicsCaptureSession2>())
        session.IsCursorCaptureEnabled(false);
      interval();
      session.StartCapture();
    } catch (...) {
      fallback();
    }
  }
  void stop_capture() noexcept {
    generation = ++next_generation;
    if (pool && frame_token.value) {
      pool.FrameArrived(frame_token);
      frame_token = {};
    }
    if (session) {
      try {
        session.Close();
      } catch (const hresult_error &) { /* Device already removed. */
      }
      session = nullptr;
    }
    if (pool) {
      try {
        pool.Close();
      } catch (const hresult_error &) { /* Pool already closed. */
      }
      pool = nullptr;
    }
    device = nullptr;
    pending = false;
  }
  void fallback() {
    stop_capture();
    pixel = true;
    next_snapshot = {};
  }
  void set_bounds() {
    visual.Size({float(w), float(h)});
    if (display_surface) display_surface.SourceSize(visual.Size());
    ComPtr<ICoreWebView2Controller3> sized;
    check_hresult(controller.As(&sized));
    check_hresult(sized->put_RasterizationScale(scale));
    check_hresult(controller->put_Bounds({0, 0, LONG(w), LONG(h)}));
  }
  void viewport(unsigned width, unsigned height) {
    ++revision;
    needs_paint_fence = true;
    fence_inflight = false;
    w = width;
    h = height;
    have_capture = false;
    pending = false;
    if (!controller)
      return;
    stop_capture();
    set_bounds();
    if (gpu)
      start_capture();
  }
  void resize(OutputSizes sizes, unsigned rate, double dpr,
              bool settle = false) {
    bool layout =
        settle || w != sizes.browser_w || h != sizes.browser_h || scale != dpr;
    bool stream = committed.stream_w != sizes.stream_w ||
                  committed.stream_h != sizes.stream_h;
    committed = sizes;
    if (fps != rate) {
      fps = rate;
      if (session)
        interval();
    }
    scale = dpr;
    if (layout)
      viewport(sizes.browser_w, sizes.browser_h);
    else if (stream && have_capture)
      pending = true;
    publish();
  }
  bool ready_to_publish(Clock::time_point now) const {
    return gpu && document_started && !holding && !awaiting_initial_paint &&
           !(paused && published_document) && now >= deadline;
  }
  void publish() {
    auto now = Clock::now();
    if (!pending || !ready_to_publish(now))
      return;
    if (auto *sent = gpu->publish(committed.stream_w, committed.stream_h)) {
      ++frames;
      stream_display.present(sent);
      frozen.reset();
      published_document |= loaded;
      remember_frozen();
      pending = false;
      const auto period = std::chrono::nanoseconds(1000000000 / fps);
      deadline = now - deadline >= period ? now + period : deadline + period;
    }
  }
  void receive() {
    if (!pool || recovering || failed)
      return;
    auto frame = pool.TryGetNextFrame();
    if (!frame)
      return;
    auto size = frame.ContentSize();
    if (size.Width != int(w) || size.Height != int(h))
      return;
    auto access = frame.Surface()
                      .as<::Windows::Graphics::DirectX::Direct3D11::
                              IDirect3DDxgiInterfaceAccess>();
    ComPtr<ID3D11Texture2D> texture;
    check_hresult(access->GetInterface(IID_PPV_ARGS(&texture)));
#ifdef URL2SPOUT_VERIFY
    if (GetEnvironmentVariableW(L"URL2SPOUT_TEST_HOLD_CAPTURES", nullptr, 0))
      return;
#endif
    gpu->update_browser(ready_to_publish(Clock::now()), [&] {
      gpu->capture(texture.Get());
      ++browser_frames;
      pending = true;
      have_capture = true;
      publish();
    });
  }
  using Json = winrt::Windows::Data::Json::JsonObject;
  using JsonValue = winrt::Windows::Data::Json::JsonValue;
  std::deque<InputCommand> inputs;
  bool input_inflight = false;
  void dispatch_input() {
    while (!input_inflight && !inputs.empty() && web && !stopped) {
      auto cmd = std::move(inputs.front());
      inputs.pop_front();
      input_inflight = true;
      auto hr = web->CallDevToolsProtocolMethod(
          to_hstring(input_method(cmd.kind)).c_str(),
          to_hstring(cmd.params).c_str(),
          Callback<ICoreWebView2CallDevToolsProtocolMethodCompletedHandler>(
              [weak = weak_from_this(),
               done = std::move(cmd.finished)](HRESULT, LPCWSTR) -> HRESULT {
                if (done)
                  done->set_value();
                if (auto self = weak.lock()) {
                  self->input_inflight = false;
                  self->dispatch_input();
                }
                return S_OK;
              })
              .Get());
      if (FAILED(hr))
        input_inflight = false;
    }
  }
  using FenceStep = std::function<void(Page &, const Json &)>;
  // All replies belong to a single controller revision. A navigation or a
  // subsequent resize invalidates the entire chain, including a late reply.
  void fence_command(const wchar_t *method, const wchar_t *args,
                     FenceStep next) {
    auto weak = weak_from_this();
    auto result = web->CallDevToolsProtocolMethod(
        method, args,
        Callback<ICoreWebView2CallDevToolsProtocolMethodCompletedHandler>(
            [weak, version = revision,
             next = std::move(next)](HRESULT hr, LPCWSTR json) -> HRESULT {
              if (auto self = weak.lock();
                  self && self->revision == version && !self->stopped) {
                try {
                  check_hresult(hr);
                  next(*self, Json::Parse(json));
                } catch (...) {
                  self->fence_inflight = false;
                  self->next_snapshot = Clock::now() + 250ms;
                }
              }
              return S_OK;
            })
            .Get());
    if (FAILED(result)) {
      fence_inflight = false;
      next_snapshot = Clock::now() + 250ms;
    }
  }
  void wait_for_paint() {
    fence_inflight = true;
    // Use an isolated world so the page cannot replace the frame scheduler or
    // Promise constructor. The script installs no listeners or DOM/CSS changes.
    fence_command(L"Page.getFrameTree", L"{}", [](Page &p, const Json &tree) {
      Json args;
      args.Insert(L"frameId", tree.GetNamedObject(L"frameTree")
                                  .GetNamedObject(L"frame")
                                  .GetNamedValue(L"id"));
      args.Insert(L"worldName",
                  JsonValue::CreateStringValue(L"url2spout-resize"));
      p.fence_command(
          L"Page.createIsolatedWorld", args.Stringify().c_str(),
          [](Page &p, const Json &world) {
            Json eval;
            eval.Insert(L"contextId",
                        world.GetNamedValue(L"executionContextId"));
            eval.Insert(L"timeout", JsonValue::CreateNumberValue(5000));
            eval.Insert(L"awaitPromise", JsonValue::CreateBooleanValue(true));
            eval.Insert(L"returnByValue", JsonValue::CreateBooleanValue(true));
            // One frame applies layout, the next runs after that paint
            // opportunity.
            const wchar_t *done = L"resolve(true)";
#ifdef URL2SPOUT_VERIFY
            if (!p.awaiting_initial_paint &&
                GetEnvironmentVariableW(L"URL2SPOUT_TEST_FENCE_DELAY", nullptr,
                                        0))
              done = L"setTimeout(()=>resolve(true),650)";
#endif
            std::wstring script =
                L"new Promise(resolve=>requestAnimationFrame(()=>{void "
                L"document.documentElement?.getBoundingClientRect();"
                L"requestAnimationFrame(()=>";
            script += done;
            script += L")}))";
            eval.Insert(L"expression", JsonValue::CreateStringValue(script));
            p.fence_command(
                L"Runtime.evaluate", eval.Stringify().c_str(),
                [](Page &p, const Json &reply) {
                  if (reply.HasKey(L"exceptionDetails") ||
                      !reply.GetNamedObject(L"result").GetNamedBoolean(L"value",
                                                                       false))
                    throw hresult_error(E_FAIL);
#ifdef URL2SPOUT_VERIFY
                  if (p.injected &&
                      GetEnvironmentVariableW(
                          L"URL2SPOUT_TEST_FENCE_DEVICE_LOSS", nullptr, 0))
                    std::ofstream(profile / "recovered-paint-ack")
                        << p.revision;
#endif
                  p.needs_paint_fence = false;
                  p.fence_inflight = false;
                  p.next_snapshot = {};
                  if (p.awaiting_initial_paint) {
                    // Creating a fresh pool here also excludes queued captures
                    // from before the first document was painted.
                    p.awaiting_initial_paint = false;
                    p.start_capture();
                  }
                });
#ifdef URL2SPOUT_VERIFY
            // The delayed renderer callback now belongs to the old device
            // revision.
            if (!p.awaiting_initial_paint && !p.injected &&
                GetEnvironmentVariableW(L"URL2SPOUT_TEST_FENCE_DEVICE_LOSS",
                                        nullptr, 0)) {
              p.injected = true;
              p.schedule_recovery();
            }
#endif
          });
    });
  }
  void snapshot() {
    ComPtr<IStream> stream;
    check_hresult(CreateStreamOnHGlobal(nullptr, TRUE, &stream));
    snapshot_inflight = true;
    auto weak = weak_from_this();
    HRESULT hr = web->CapturePreview(
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, stream.Get(),
        Callback<ICoreWebView2CapturePreviewCompletedHandler>(
            [weak, stream, version = revision](HRESULT result) -> HRESULT {
              if (auto self = weak.lock(); self && !self->stopped) {
                self->snapshot_inflight = false;
                if (version != self->revision || self->recovering ||
                    !self->loaded)
                  return S_OK;
                try {
                  check_hresult(result);
                  auto png = stream;
#ifdef URL2SPOUT_VERIFY
                  bool stale_test =
                      GetEnvironmentVariableW(L"URL2SPOUT_TEST_STALE_PNG",
                                              nullptr, 0) != 0;
                  bool substituted = stale_test && self->w == 500 &&
                                     self->verification_wide_png;
                  if (substituted)
                    png.Swap(self->verification_wide_png);
                  if (substituted)
                    self->verification_wide_png.Reset();
#endif
                  if (!decode_snapshot(imaging.Get(), png.Get(), self->w,
                                       self->h, self->scale,
                                       GetDpiForWindow(host),
                                       self->snapshot_scale, self->pixels)) {
#ifdef URL2SPOUT_VERIFY
                    if (substituted)
                      std::ofstream(profile / "discarded-wide-png")
                          << "800x450";
#endif
                    return S_OK;
                  }
#ifdef URL2SPOUT_VERIFY
                  if (stale_test && self->w == 800)
                    self->verification_wide_png = png;
#endif
#ifdef URL2SPOUT_VERIFY
                  if (GetEnvironmentVariableW(L"URL2SPOUT_TEST_HOLD_CAPTURES",
                                              nullptr, 0))
                    return S_OK;
#endif
                  self->gpu->update_browser(
                      self->ready_to_publish(Clock::now()), [&] {
                        self->gpu->pixels(self->pixels.data(), self->w,
                                          self->h);
                        ++self->browser_frames;
                        self->have_capture = true;
                        self->pending = true;
                        self->publish();
                      });
                } catch (...) {
                  self->handle_failure(problem());
                }
              }
              return S_OK;
            })
            .Get());
    if (FAILED(hr)) {
      snapshot_inflight = false;
      check_hresult(hr);
    }
  }
  bool frozen_pixels() const {
    return pixel && (holding || (paused && published_document));
  }
  void fresh_pixel_capture() {
    // A snapshot issued before release might complete after it. Wait for the
    // post-release image before publishing the committed size or resumed page.
    ++revision;
    have_capture = pending = fence_inflight = false;
    next_snapshot = {};
  }
  void remember_frozen() noexcept {
    // Device removal invalidates even staging textures. Keep one CPU copy at
    // the freeze boundary. A contended sender can be sampled on a later timer
    // tick.
    if ((!holding && !paused) || !gpu || !frames || frozen || recovering ||
        Clock::now() < next_backup)
      return;
#ifdef URL2SPOUT_VERIFY
    if (GetEnvironmentVariableW(L"URL2SPOUT_TEST_NO_FREEZE_BACKUP", nullptr, 0))
      return;
#endif
    next_backup = Clock::now() + 100ms;
    try {
      frozen = gpu->save_frozen();
    } catch (...) {
      // Failure to back up a preview cannot turn a successful send into a
      // failure.
    }
  }
  void thaw() {
    if (!paused && !holding && !recovering) {
      frozen.reset();
      next_backup = {};
    }
  }
  void schedule_recovery() {
#ifdef URL2SPOUT_VERIFY
    if (injected)
      std::ofstream(profile / "device-loss-detected") << "1";
#endif
    ++revision;
    // The old revision's eventual reply cannot clear this flag. Preserve
    // needs_paint_fence so the recreated device waits for a fresh reply.
    fence_inflight = false;
    stop_capture();
    have_capture = false;
    // A physical removal/allocation failure can predate the freeze readback.
    // Never report that this frozen image was restored without recoverable
    // bytes.
    frozen_unavailable = (paused || holding) && frames && !frozen;
    gpu.reset();
    recovering = true;
    retry_at = Clock::now() + 500ms;
  }
  void handle_failure(std::string why) {
    if (gpu && FAILED(gpu->capture_device()->GetDeviceRemovedReason())) {
      schedule_recovery();
      return;
    }
    if (!pixel && pool) {
      fallback();
      return;
    }
    fail(std::move(why));
  }
  Clock::time_point next_device_check{};
  void tick() {
    auto now = Clock::now();
    if (recovering) {
      if ((paused || holding) && frames && !frozen) {
        frozen_unavailable = true;
        return;
      }
      frozen_unavailable = false;
      if (now < retry_at)
        return;
      try {
        if (!gpu)
          gpu = std::make_unique<Graphics>(name);
        if (frozen) {
          if (!gpu->restore(*frozen)) {
            retry_at = now + 50ms;
            return;
          }
          gpu->with_preview(OutputView::Stream, [&](auto *image) {
            stream_display.present(image);
            return true;
          });
        }
        start_capture();
        recovering = false;
        retries = 0;
        thaw();
#ifdef URL2SPOUT_VERIFY
        if (injected)
          std::ofstream(profile / "device-recovered") << "ready";
#endif
      } catch (...) {
        gpu.reset();
        if (++retries >= 3) {
          fail("Graphics device unavailable. Stop and restart this source.");
          recovering = false;
        }
        retry_at = now + 1s;
      }
      return;
    }
    if (!loaded || failed)
      return;
    // A removed device can stop producing capture callbacks entirely.
    if (now >= next_device_check && gpu) {
      next_device_check = now + 1s;
      HRESULT health = gpu->capture_device()->GetDeviceRemovedReason();
#ifdef URL2SPOUT_VERIFY
      if (!injected && frames >= 3 &&
          GetEnvironmentVariableW(L"URL2SPOUT_TEST_DEVICE_LOSS", nullptr, 0)) {
        injected = true;
        health = DXGI_ERROR_DEVICE_REMOVED;
      }
#endif
      if (FAILED(health)) {
        schedule_recovery();
        return;
      }
    }
    remember_frozen();
    if ((holding && offered && display.attached()) ||
        (frozen_pixels() && !browser_thumbnail_requested))
      return;
    if (awaiting_initial_paint) {
      if (!fence_inflight && now >= next_snapshot)
        wait_for_paint();
      return;
    }
    // A direct browser visual can reflow during a hold without a capture pool.
    // If it detaches, restart capture for the browser thumbnail at this viewport.
    if (holding && offered && !pixel && !pool)
      start_capture();
    if (!pixel && !have_capture && now - capture_start > 3s)
      fallback();
    if (pixel && !snapshot_inflight && now >= next_snapshot) {
      next_snapshot = now + std::chrono::nanoseconds(1000000000 / fps);
      if (needs_paint_fence) {
        if (!fence_inflight)
          wait_for_paint();
      } else {
        browser_thumbnail_requested = false;
        snapshot();
      }
    }
    publish();
  }
  void detach_display() {
    stream_display.detach();
    display.detach();
    display_surface = nullptr;
    display_hwnd = 0;
  }
  bool place_display(intptr_t hwnd, Api::Placement placement) {
    if (!hwnd || !visual || !gpu)
      return false;
    detach_display();
    try {
      if (placement.view == OutputView::Stream) {
        if (!gpu->with_preview(placement.view, [&](auto *image) {
              return stream_display.attach(hwnd, placement,
                                           gpu->capture_device(), image);
            }))
          return false;
      } else {
        auto surface = compositor.CreateVisualSurface();
        surface.SourceVisual(visual);
        surface.SourceSize(visual.Size());
        display.attach(compositor, reinterpret_cast<HWND>(hwnd), surface);
        display_surface = surface;
        display.place(placement.panel, placement.clip,
                      placement.pixels_per_point);
      }
      selected = placement.view;
      display_hwnd = hwnd;
      return true;
    } catch (...) {
      detach_display();
      return false;
    }
  }
  void close() {
    detach_display();
    stopped = true;
    ++revision;
    stop_capture();
    if (controller)
      controller->Close();
    gpu.reset();
  }
  void info(Stats &s) {
    s = {};
    s.frames = frames;
    s.browser_frames = browser_frames;
    s.path = pixel ? 2 : 1;
    s.failed = failed || recovering;
    strncpy_s(s.name, gpu ? gpu->registered_name().c_str() : name.c_str(),
              _TRUNCATE);
    strncpy_s(s.error,
              frozen_unavailable
                  ? "Graphics device lost before the frozen frame could be "
                    "saved. Resume or finish the resize to reconnect."
              : recovering ? "Reconnecting graphics device"
                           : error.c_str(),
              _TRUNCATE);
  }
};
LRESULT CALLBACK wndproc(HWND hwnd, UINT msg, WPARAM w, LPARAM l) {
  if (msg == move_message) {
    if (auto placement = placements.take(w)) {
#ifdef URL2SPOUT_VERIFY
      if (GetEnvironmentVariableW(L"URL2SPOUT_TEST_PREVIEW_DELAY", nullptr,
                                  0) &&
          fs::remove(profile / "stall-next-move")) {
        std::ofstream(profile / "move-stalled") << "1";
        std::this_thread::sleep_for(950ms);
        std::ofstream(profile / "move-resumed") << "1";
      }
      if (GetEnvironmentVariableW(L"URL2SPOUT_TEST_PREVIEW_DELAY", nullptr,
                                  0)) {
        auto r = placement->panel;
        if(fs::exists(profile/"move-resumed"))
          std::ofstream(profile/"applied-after-stall",std::ios::app)<<r.right<<"\n";
        std::ofstream(profile / "applied-placement")
            << r.left << " " << r.top << " " << r.right << " " << r.bottom
            << " " << placement->pixels_per_point;
      }
#endif
      auto page = pages.find(w);
      if (page != pages.end() && page->second->display_hwnd)
        try {
          auto &p = *page->second;
          if (placement->view != p.selected)
            return 0;
          if (p.selected == OutputView::Stream)
            p.stream_display.place(*placement);
          else
            p.display.place(placement->panel, placement->clip,
                            placement->pixels_per_point);
        } catch (const hresult_error &error) {
          // Keep the last successfully presented rectangle. Presentation failures
          // must not tear down the independent capture session.
          OutputDebugStringW(error.message().c_str());
        }
    }
    return 0;
  }
  if (msg == command_message) {
    std::unique_ptr<std::function<void()>> command(
        reinterpret_cast<std::function<void()> *>(l));
    (*command)();
    return 0;
  }
  if (msg == frame_message) {
    auto it = pages.find(w);
    if (it != pages.end() && it->second->generation == uint64_t(l)) {
      try {
        it->second->receive();
      } catch (...) {
        it->second->handle_failure(problem());
      }
    }
    return 0;
  }
  if (msg == WM_TIMER) {
    for (auto &[id, page] : pages) {
      try {
        page->tick();
      } catch (...) {
        page->handle_failure(problem());
      }
    }
    return 0;
  }
  if (msg == WM_CLOSE) {
    PostQuitMessage(0);
    return 0;
  }
  return DefWindowProcW(hwnd, msg, w, l);
}

// COM objects and their callbacks belong to this thread. The egui thread only
// submits synchronous commands and never owns a browser or a D3D context.
template <class F> auto on_sta(F fn) {
  auto task =
      std::make_shared<std::packaged_task<decltype(fn())()>>(std::move(fn));
  auto result = task->get_future();
  // Dispatch outside a SendMessage callback so WebView2 may make outgoing COM
  // calls.
  auto *command = new std::function<void()>([task] { (*task)(); });
  if (!PostMessageW(host, command_message, 0,
                    reinterpret_cast<LPARAM>(command))) {
    auto error = GetLastError();
    delete command;
    throw_hresult(HRESULT_FROM_WIN32(error));
  }
  return result.get();
}
template <class F> void with_page(uint64_t id, F fn) {
  on_sta([&] {
    auto it = pages.find(id);
    if (it != pages.end()) {
      try {
        fn(*it->second);
      } catch (...) {
        it->second->handle_failure(problem());
      }
    }
  });
}
int open_page(uint64_t id, const Options *o, Stats *out) {
  try {
    return on_sta([&] {
      if (pages.contains(id))
        throw std::runtime_error("Source is already running");
      auto page = std::make_shared<Page>(id, *o);
      page->open();
      pages.emplace(id, page);
      page->info(*out);
      if (pages.size() == 1)
        SetTimer(host, 1, 16, nullptr);
      return 1;
    });
  } catch (...) {
    *out = {};
    strncpy_s(out->error, problem().c_str(), _TRUNCATE);
    return 0;
  }
}
void remove_page(uint64_t id) {
  auto it = pages.find(id);
  if (it != pages.end()) {
    try {
      it->second->close();
    } catch (...) {
    }
    pages.erase(it);
  }
  if (pages.empty())
    KillTimer(host, 1);
}
void close_page(uint64_t id) {
  placements.detach(id);
  offers.take(id);
  on_sta([=] { remove_page(id); });
}
void pause_page(uint64_t id, int pause) {
  with_page(id, [=](Page &p) {
    bool releasing_frozen_pixels =
        p.paused && !pause && p.pixel && p.published_document;
    p.paused = pause != 0;
    if (p.paused)
      p.browser_thumbnail_requested = false;
    p.remember_frozen();
    if (p.paused && !p.published_document && !p.awaiting_initial_paint) {
      ++p.revision;
      p.fence_inflight = false;
      p.awaiting_initial_paint = true;
      p.stop_capture();
    }
    if (!p.paused) {
      p.thaw();
      if (releasing_frozen_pixels)
        p.fresh_pixel_capture();
      if (p.awaiting_initial_paint) {
        ++p.revision;
        p.fence_inflight = false;
        p.awaiting_initial_paint = false;
        if (p.controller && !p.recovering)
          p.start_capture();
      }
      p.deadline = {};
      p.publish();
    }
  });
}
void reload_page(uint64_t id) {
  with_page(id, [](Page &p) {
    if (p.web)
      check_hresult(p.web->Reload());
  });
}
int navigate_page(uint64_t id, const char *url) {
  try {
    return on_sta([=] {
      auto p = pages.at(id);
      if (!p->web || p->stopped)
        return 0;
      std::wstring next(to_hstring(url));
      check_hresult(p->web->Navigate(next.c_str()));
      p->url = std::move(next);
      return 1;
    });
  } catch (...) {
    return 0;
  }
}
void style_page(uint64_t id, const char *js) {
  with_page(id, [=](Page &p) {
    p.js = to_hstring(js);
    if (p.web)
      check_hresult(p.web->ExecuteScript(p.js.c_str(), nullptr));
  });
}
void begin_resize(uint64_t id) {
  offers.take(id);
  with_page(id, [](Page &p) {
    if (p.holding)
      return;
    p.holding = true;
    p.remember_frozen();
    p.browser_thumbnail_requested = false;
    p.offered = false;
  });
}
void offer_viewport(uint64_t id, unsigned w, unsigned h) {
  if (!offers.put(id, {w, h}))
    return;
  auto *command = new std::function<void()>([id] {
    auto size = offers.take(id);
    auto it = pages.find(id);
    if (!size || it == pages.end() || !it->second->holding)
      return;
    auto &p = *it->second;
    p.offered = true;
    try {
      p.viewport(size->first, size->second);
    } catch (...) {
      p.handle_failure(problem());
    }
  });
  if (!PostMessageW(host, command_message, 0,
                    reinterpret_cast<LPARAM>(command))) {
    delete command;
    offers.take(id);
  }
}
void end_resize(uint64_t id, OutputSizes sizes, int commit) {
  offers.take(id);
  with_page(id, [=](Page &p) {
    if (!p.holding)
      return;
    p.holding = false;
    p.thaw();
    if (p.pixel && !p.offered)
      p.fresh_pixel_capture();
    p.resize(commit ? sizes : p.committed, p.fps, p.scale, p.offered);
    p.offered = false;
  });
}
void resize_page(uint64_t id, OutputSizes sizes, unsigned fps, float scale) {
  with_page(id, [=](Page &p) { p.resize(sizes, fps, scale); });
}
void stats(uint64_t id, Stats *out) {
  *out = {};
  with_page(id, [&](Page &p) { p.info(*out); });
}
int preview(uint64_t id, OutputView view, unsigned w, unsigned h,
            uint8_t *data) {
  try {
    return on_sta([=] {
      auto &p = *pages.at(id);
      if (view == OutputView::Browser && p.frozen_pixels())
        p.browser_thumbnail_requested = true;
      return p.gpu ? p.gpu->preview(view, w, h, data) : 0;
    });
  } catch (...) {
    return 0;
  }
}
// The source visual stays untransformed. This surface samples that visual
// in compositor space, independently of the capture pool and sender.
int place_preview(uint64_t id, intptr_t hwnd, Api::Placement placement) {
  placements.detach(id);
  try {
    auto attached = on_sta([=] {
      auto p = pages.at(id);
      return p->place_display(hwnd, placement);
    });
    if (attached)
      placements.attach(id, placement.view);
    return attached;
  } catch (...) {
    return 0;
  }
}
int move_preview(uint64_t id, Api::Placement placement) {
#ifdef URL2SPOUT_VERIFY
  if (GetEnvironmentVariableW(L"URL2SPOUT_TEST_PREVIEW_DELAY", nullptr, 0) &&
      fs::exists(profile / "move-stalled") &&
      !fs::exists(profile / "move-resumed"))
    std::ofstream(profile / "moves-during-stall", std::ios::app)
        << placement.panel.right << "\n";
#endif
  const auto result = placements.put(id, placement);
  if (result != PreviewMoves::post)
    return result == PreviewMoves::queued;
  if (PostMessageW(host, move_message, id, 0))
    return 1;
  placements.take(id);
  return 0;
}
void detach_preview(uint64_t id) {
  placements.detach(id);
  with_page(id, [](Page &p) { p.detach_display(); });
}
void page_input(uint64_t id, InputKind kind, const char *params) {
  submit_input(kind, params, [&](InputCommand cmd) {
    with_page(id, [&](Page &p) {
      if (!p.web || p.stopped)
        return;
      p.inputs.push_back(std::move(cmd));
      p.dispatch_input();
    });
  });
}
using CacheResult = std::shared_ptr<std::promise<bool>>;
HRESULT clear_disk_cache(ICoreWebView2 *web,
                         ComPtr<ICoreWebView2Controller> temporary,
                         CacheResult done) {
  ComPtr<ICoreWebView2_13> api;
  ComPtr<ICoreWebView2Profile> profile_api;
  ComPtr<ICoreWebView2Profile2> clear;
  HRESULT hr = web->QueryInterface(IID_PPV_ARGS(&api));
  if (SUCCEEDED(hr))
    hr = api->get_Profile(&profile_api);
  if (SUCCEEDED(hr))
    hr = profile_api.As(&clear);
  if (SUCCEEDED(hr))
    hr = clear->ClearBrowsingData(
        COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE,
        Callback<ICoreWebView2ClearBrowsingDataCompletedHandler>(
            [done, temporary](HRESULT result) -> HRESULT {
              if (temporary)
                temporary->Close();
              done->set_value(SUCCEEDED(result));
              return S_OK;
            })
            .Get());
  return hr;
}
int cache() {
  auto done = std::make_shared<std::promise<bool>>();
  auto result = done->get_future();
  auto hr = on_sta([&] {
    for (auto &[id, page] : pages)
      if (page->web)
        return clear_disk_cache(page->web.Get(), nullptr, done);
    // With zero sources, a transient controller opens the same browser profile.
    return environment->CreateCoreWebView2CompositionController(
        host,
        Callback<
            ICoreWebView2CreateCoreWebView2CompositionControllerCompletedHandler>(
            [done](HRESULT hr,
                   ICoreWebView2CompositionController *comp) -> HRESULT {
              ComPtr<ICoreWebView2Controller> ctrl;
              ComPtr<ICoreWebView2> web;
              if (SUCCEEDED(hr))
                hr = comp->QueryInterface(IID_PPV_ARGS(&ctrl));
              if (SUCCEEDED(hr))
                hr = ctrl->get_CoreWebView2(&web);
              if (SUCCEEDED(hr))
                hr = clear_disk_cache(web.Get(), ctrl, done);
              if (FAILED(hr)) {
                if (ctrl)
                  ctrl->Close();
                done->set_value(false);
              }
              return S_OK;
            })
            .Get());
  });
  return SUCCEEDED(hr) && result.wait_for(15s) == std::future_status::ready &&
         result.get();
}
const Api api = {open_page,  close_page,    pause_page,     reload_page,
                 style_page, resize_page,   stats,          preview,
                 cache,      navigate_page, begin_resize,   offer_viewport,
                 end_resize, place_preview, detach_preview, move_preview,
                 page_input};

void browser_thread(HINSTANCE instance, std::promise<std::string> ready) {
  bool started = false;
  try {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    init_apartment(apartment_type::single_threaded);
    winrt::Windows::System::DispatcherQueueController queue{nullptr};
    DispatcherQueueOptions options{sizeof(options), DQTYPE_THREAD_CURRENT,
                                   DQTAT_COM_STA};
    check_hresult(CreateDispatcherQueueController(
        options,
        reinterpret_cast<ABI::Windows::System::IDispatcherQueueController **>(
            put_abi(queue))));
    compositor = Compositor();
    check_hresult(CoCreateInstance(CLSID_WICImagingFactory, nullptr,
                                   CLSCTX_INPROC_SERVER,
                                   IID_PPV_ARGS(&imaging)));
    WNDCLASSW wc{};
    wc.hInstance = instance;
    wc.lpfnWndProc = wndproc;
    wc.lpszClassName = L"Url2SpoutCaptureHost";
    if (!RegisterClassW(&wc))
      throw_last_error();
    host = CreateWindowExW(WS_EX_TOOLWINDOW, wc.lpszClassName, L"", WS_POPUP, 0,
                           0, 1920, 1080, nullptr, nullptr, instance, nullptr);
    if (!host)
      throw_last_error();
    HRESULT status = E_PENDING;
    check_hresult(CreateCoreWebView2EnvironmentWithOptions(
        nullptr, (profile / L"WebView2").c_str(), nullptr,
        Callback<ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler>(
            [&](HRESULT hr, ICoreWebView2Environment *e) -> HRESULT {
              status = SUCCEEDED(hr)
                           ? e->QueryInterface(IID_PPV_ARGS(&environment))
                           : hr;
              return S_OK;
            })
            .Get()));
    MSG msg{};
    while (status == E_PENDING && GetMessageW(&msg, nullptr, 0, 0) > 0) {
      TranslateMessage(&msg);
      DispatchMessageW(&msg);
    }
    check_hresult(status);
    ready.set_value({});
    started = true;
    while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
      TranslateMessage(&msg);
      DispatchMessageW(&msg);
    }
  } catch (...) {
    if (!started)
      ready.set_value(problem());
  }
  while (!pages.empty())
    remove_page(pages.begin()->first);
  environment.Reset();
  imaging.Reset();
  compositor = nullptr;
  if (host)
    DestroyWindow(host);
}
} // namespace
int WINAPI wWinMain(HINSTANCE instance, HINSTANCE, PWSTR, int) {
  std::thread worker;
  int code = 1;
  try {
    profile = _wgetenv(L"URL2SPOUT_PROFILE")
                  ? fs::path(_wgetenv(L"URL2SPOUT_PROFILE"))
                  : fs::path(_wgetenv(L"LOCALAPPDATA")) / L"url2spout";
    fs::create_directories(profile);
    wchar_t exe[32768]{};
    if (!GetModuleFileNameW(nullptr, exe, 32768))
      throw_last_error();
    auto ui = LoadLibraryW(
        (fs::path(exe).parent_path() / L"url2spout_ui.dll").c_str());
    if (!ui)
      throw_last_error();
    auto run = reinterpret_cast<int (*)(const Api *)>(
        GetProcAddress(ui, "url2spout_run_v7"));
    if (!run)
      throw_last_error();
    std::promise<std::string> ready;
    auto status = ready.get_future();
    worker = std::thread(browser_thread, instance, std::move(ready));
    auto error = status.get();
    if (!error.empty())
      throw std::runtime_error(error);
    code = run(&api);
    PostMessageW(host, WM_CLOSE, 0, 0);
  } catch (...) {
    auto error = problem();
    std::ofstream(profile / L"host-error.txt") << error;
    if (!_wgetenv(L"URL2SPOUT_CASE")) {
      auto msg = L"Could not start url2spout. Check that Microsoft Edge "
                 L"WebView2 Runtime is installed.\n请检查是否已安装 Microsoft "
                 L"Edge WebView2 运行时。\n\n" +
                 std::wstring(to_hstring(error));
      MessageBoxW(nullptr, msg.c_str(), L"url2spout", MB_OK | MB_ICONERROR);
    }
    if (host)
      PostMessageW(host, WM_CLOSE, 0, 0);
  }
  if (worker.joinable())
    worker.join();
  return code;
}
