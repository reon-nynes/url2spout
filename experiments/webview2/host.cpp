// Measurement host. The production Rust control window and Spout sender are
// reused.
#include "bridge.h"
#include "graphics.h"
#include <DispatcherQueue.h>
#include <WebView2.h>
#include <chrono>
#include <filesystem>
#include <fstream>
#include <map>
#include <memory>
#include <windows.graphics.directx.direct3d11.interop.h>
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
constexpr UINT frame_message = WM_APP + 45;
HWND host;
Compositor compositor{nullptr};
ComPtr<ICoreWebView2Environment3> environment;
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
    return "Unknown capture failure";
  }
}

struct Page : std::enable_shared_from_this<Page> {
  Graphics gpu;
  uint64_t id, generation = ++next_generation, frames = 0;
  unsigned w, h, fps;
  double scale;
  std::wstring url, js;
  bool stopped = false, paused = false, pending = false;
  bool clocked =
      GetEnvironmentVariableW(L"URL2SPOUT_WGC_NATIVE_PACING", nullptr, 0) == 0;
  using Clock = std::chrono::steady_clock;
  Clock::time_point deadline{};
  std::string error;
  ContainerVisual visual{nullptr};
  GraphicsCaptureItem item{nullptr};
  Direct3D11CaptureFramePool pool{nullptr};
  GraphicsCaptureSession session{nullptr};
  Direct3D11::IDirect3DDevice device{nullptr};
  ComPtr<ICoreWebView2CompositionController> composition;
  ComPtr<ICoreWebView2Controller> controller;
  ComPtr<ICoreWebView2> web;
  event_token frame_token{};
  Page(uint64_t key, const Options &o)
      : gpu(o.name), id(key), w(o.width), h(o.height), fps(o.fps),
        scale(o.scale), url(to_hstring(o.url)), js(to_hstring(o.style_script)) {
  }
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
                  self->connect(c);
                } catch (...) {
                  self->error = problem();
                }
              }
              return S_OK;
            })
            .Get()));
  }
  void connect(ICoreWebView2CompositionController *c) {
    composition = c;
    check_hresult(composition.As(&controller));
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
    ComPtr<IDXGIDevice> dxgi;
    check_hresult(gpu.capture_device()->QueryInterface(IID_PPV_ARGS(&dxgi)));
    check_hresult(CreateDirect3D11DeviceFromDXGIDevice(
        dxgi.Get(), reinterpret_cast<IInspectable **>(put_abi(device))));
    item = GraphicsCaptureItem::CreateFromVisual(visual);
    pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2,
        {int(w), int(h)});
    // WinRT notifies on its worker. Spout and the D3D context stay on the STA.
    frame_token = pool.FrameArrived(
        [key = id, version = generation](auto const &, auto const &) {
          PostMessageW(host, frame_message, key, version);
        });
    session = pool.CreateCaptureSession(item);
    session.IsCursorCaptureEnabled(false);
    interval();
    auto weak = weak_from_this();
    EventRegistrationToken token{};
    check_hresult(web->add_NavigationCompleted(
        Callback<ICoreWebView2NavigationCompletedEventHandler>(
            [weak](ICoreWebView2 *,
                   ICoreWebView2NavigationCompletedEventArgs *args) -> HRESULT {
              if (auto self = weak.lock(); self && !self->stopped) {
                BOOL ok = FALSE;
                args->get_IsSuccess(&ok);
                if (ok)
                  self->web->ExecuteScript(self->js.c_str(), nullptr);
                else
                  self->error = "WebView2 navigation failed";
              }
              return S_OK;
            })
            .Get(),
        &token));
    session.StartCapture();
    check_hresult(web->Navigate(url.c_str()));
  }
  void interval() {
    // A capture minimum is rounded to available display frames. Give the
    // publisher headroom and use its own clock to hit the requested rate.
    session.MinUpdateInterval(winrt::Windows::Foundation::TimeSpan{
        10000000 / (fps * (clocked ? 2 : 1))});
    deadline = {};
  }
  void set_bounds() {
    visual.Size({float(w), float(h)});
    ComPtr<ICoreWebView2Controller3> sized;
    check_hresult(controller.As(&sized));
    check_hresult(sized->put_RasterizationScale(scale));
    check_hresult(controller->put_Bounds({0, 0, LONG(w), LONG(h)}));
  }
  void publish() {
    auto now = Clock::now();
    if (paused || !pending || (clocked && now < deadline))
      return;
    if (gpu.publish(w, h)) {
      ++frames;
      pending = false;
      if (clocked) {
        const auto period = std::chrono::nanoseconds(1000000000 / fps);
        deadline =
            (now - deadline >= period) ? now + period : deadline + period;
      }
    }
  }
  void receive() {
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
    gpu.capture(texture.Get());
    pending = true;
    publish();
  }
  void close() {
    stopped = true;
    if (pool)
      pool.FrameArrived(frame_token);
    if (session)
      session.Close();
    if (pool)
      pool.Close();
    if (controller)
      controller->Close();
    gpu.stop();
  }
  void info(Stats &s) {
    s = {};
    s.frames = frames;
    s.path = 1;
    s.failed = !error.empty();
    strncpy_s(s.name, gpu.registered_name().c_str(), _TRUNCATE);
    strncpy_s(s.error, error.c_str(), _TRUNCATE);
  }
};
LRESULT CALLBACK wndproc(HWND hwnd, UINT msg, WPARAM w, LPARAM l) {
  if (msg == frame_message) {
    auto it = pages.find(w);
    if (it != pages.end() && it->second->generation == uint64_t(l)) {
      try {
        it->second->receive();
      } catch (...) {
        it->second->error = problem();
      }
    }
    return 0;
  }
  if (msg == WM_TIMER) {
    for (auto &[id, page] : pages) {
      if (page->pending)
        try {
          page->publish();
        } catch (...) {
          page->error = problem();
        }
    }
    return 0;
  }
  return DefWindowProcW(hwnd, msg, w, l);
}
int open_page(uint64_t id, const Options *o, Stats *out) {
  try {
    auto p = std::make_shared<Page>(id, *o);
    p->open();
    pages.emplace(id, p);
    p->info(*out);
    return 1;
  } catch (...) {
    *out = {};
    strncpy_s(out->error, problem().c_str(), _TRUNCATE);
    return 0;
  }
}
void close_page(uint64_t id) {
  if (auto it = pages.find(id); it != pages.end()) {
    try {
      it->second->close();
    } catch (...) {
    }
    pages.erase(it);
  }
}
void pause_page(uint64_t id, int v) {
  auto &p = *pages.at(id);
  p.paused = v != 0;
  if (!p.paused)
    try {
      p.publish();
    } catch (...) {
      p.error = problem();
    }
}
void reload_page(uint64_t id) {
  auto &p = *pages.at(id);
  if (p.web) {
    p.error.clear();
    p.web->Reload();
  }
}
void style_page(uint64_t id, const char *js) {
  auto &p = *pages.at(id);
  p.js = to_hstring(js);
  if (p.web)
    p.web->ExecuteScript(p.js.c_str(), nullptr);
}
void resize_page(uint64_t id, unsigned w, unsigned h, unsigned fps,
                 float scale) {
  auto &p = *pages.at(id);
  p.w = w;
  p.h = h;
  p.fps = fps;
  p.scale = scale;
  p.pending = false;
  try {
    if (p.controller)
      p.set_bounds();
    if (p.pool)
      p.pool.Recreate(p.device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2,
                      {int(w), int(h)});
    if (p.session)
      p.interval();
  } catch (...) {
    p.error = problem();
  }
}
void stats(uint64_t id, Stats *s) { pages.at(id)->info(*s); }
int preview(uint64_t id, unsigned w, unsigned h, uint8_t *data) {
  try {
    return pages.at(id)->gpu.preview(w, h, data);
  } catch (...) {
    return 0;
  }
}
int cache() {
  return 0;
} // Cache management is outside the renderer measurement.
const Api api = {open_page,   close_page, pause_page, reload_page, style_page,
                 resize_page, stats,      preview,    cache};
} // namespace
int WINAPI wWinMain(HINSTANCE instance, HINSTANCE, PWSTR, int) {
  fs::path profile =
      _wgetenv(L"URL2SPOUT_PROFILE")
          ? fs::path(_wgetenv(L"URL2SPOUT_PROFILE"))
          : fs::path(_wgetenv(L"LOCALAPPDATA")) / L"url2spout-edge-probe";
  fs::create_directories(profile);
  if (!_wgetenv(L"URL2SPOUT_PROFILE"))
    _wputenv_s(L"URL2SPOUT_PROFILE", profile.c_str());
  try {
    init_apartment(apartment_type::single_threaded);
    winrt::Windows::System::DispatcherQueueController queue{nullptr};
    DispatcherQueueOptions options{sizeof(options), DQTYPE_THREAD_CURRENT,
                                   DQTAT_COM_STA};
    check_hresult(CreateDispatcherQueueController(
        options,
        reinterpret_cast<ABI::Windows::System::IDispatcherQueueController **>(
            put_abi(queue))));
    compositor = Compositor();
    WNDCLASSW wc{};
    wc.hInstance = instance;
    wc.lpfnWndProc = wndproc;
    wc.lpszClassName = L"Url2SpoutCaptureHost";
    RegisterClassW(&wc);
    host = CreateWindowExW(WS_EX_TOOLWINDOW, wc.lpszClassName, L"", WS_POPUP, 0,
                           0, 1920, 1080, nullptr, nullptr, instance, nullptr);
    if (!host)
      throw_last_error();
    bool ready = false;
    HRESULT status = E_FAIL;
    check_hresult(CreateCoreWebView2EnvironmentWithOptions(
        nullptr, (profile / L"WebView2").c_str(), nullptr,
        Callback<ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler>(
            [&](HRESULT hr, ICoreWebView2Environment *e) -> HRESULT {
              status = SUCCEEDED(hr)
                           ? e->QueryInterface(IID_PPV_ARGS(&environment))
                           : hr;
              ready = true;
              return S_OK;
            })
            .Get()));
    MSG msg{};
    while (!ready && GetMessageW(&msg, nullptr, 0, 0) > 0) {
      TranslateMessage(&msg);
      DispatchMessageW(&msg);
    }
    check_hresult(status);
    SetTimer(host, 1, 33, nullptr);
    wchar_t exe[32768]{};
    GetModuleFileNameW(nullptr, exe, 32768);
    auto ui = LoadLibraryW(
        (fs::path(exe).parent_path() / L"url2spout_ui.dll").c_str());
    if (!ui)
      throw_last_error();
    auto run = reinterpret_cast<int (*)(const Api *)>(
        GetProcAddress(ui, "url2spout_run"));
    if (!run)
      throw_last_error();
    int rc = run(&api);
    while (!pages.empty())
      close_page(pages.begin()->first);
    KillTimer(host, 1);
    DestroyWindow(host);
    environment.Reset();
    compositor = nullptr;
    return rc;
  } catch (...) {
    std::ofstream(profile / L"host-error.txt") << problem();
    return 1;
  }
}
