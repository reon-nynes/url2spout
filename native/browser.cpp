#include "bridge.h"
#include "page_input.h"
#include "preview_moves.h"
#include "texture_preview.h"
#include "viewport_offers.h"

#include "graphics.h"
#include "include/cef_browser.h"
#include "include/cef_client.h"
#include "include/cef_parser.h"
#include "include/cef_request_context.h"
#include "include/cef_task.h"
#ifdef URL2SPOUT_VERIFY
#include <filesystem>
#include <fstream>
#endif
#include <atomic>
#include <chrono>
#include <cmath>
#include <functional>
#include <future>
#include <map>
#include <memory>
#include <thread>

namespace {
class Action final : public CefTask {
public:
  explicit Action(std::function<void()> fn) : fn_(std::move(fn)) {}
  void Execute() override { fn_(); }

private:
  std::function<void()> fn_;
  IMPLEMENT_REFCOUNTING(Action);
};
template <typename F> auto on_ui(F fn) -> decltype(fn()) {
  auto task =
      std::make_shared<std::packaged_task<decltype(fn())()>>(std::move(fn));
  auto result = task->get_future();
  if (CefCurrentlyOn(TID_UI))
    (*task)();
  else if (!CefPostTask(TID_UI, new Action([task] { (*task)(); })))
    throw std::runtime_error("CEF UI thread unavailable");
  return result.get();
}
ViewportOffers offers;
PreviewMoves placements;
std::atomic<int> open_browsers{0};
class Page final : public CefClient,
                   public CefRenderHandler,
                   public CefLifeSpanHandler,
                   public CefLoadHandler,
                   public CefRequestHandler,
                   public CefDevToolsMessageObserver {
public:
  explicit Page(const Options &o)
      : url(o.url), script(o.style_script), width(o.sizes.browser_w),
        height(o.sizes.browser_h), fps(o.fps), scale(o.scale),
        pixel(o.pixel != 0), committed(o.sizes), graphics(o.name) {}
  CefRefPtr<CefBrowser> browser;
  std::string url, script, error;
  unsigned width, height, fps;
  float scale;
  bool pixel, paused = false, stopping = false, received = false,
              fallback_pending = false, load_failed = false;
  OutputSizes committed;
  OutputView selected = OutputView::Browser;
  bool offered = false;
  bool holding = false;
  bool retry_scheduled = false, first_document_loaded = false,
       received_document = false, published_document = false;
  uint64_t frames = 0, browser_frames = 0;
  Graphics graphics;
  PreviewSurface display;
  void start() {
    first_document_loaded = false;
    CefWindowInfo window;
    window.SetAsWindowless(nullptr);
    window.shared_texture_enabled = !pixel;
    CefBrowserSettings settings;
    settings.windowless_frame_rate = fps;
    settings.background_color = 0;
    if (!CefBrowserHost::CreateBrowserSync(window, this, url, settings, nullptr,
                                           nullptr))
      throw std::runtime_error("Chromium rejected offscreen browser creation");
  }
  void publish() {
    // A restored paused page needs one document frame to register its sender.
    if (retry_scheduled || stopping || holding || !received ||
        (paused && (published_document || !received_document)))
      return;
    if (auto *sent = graphics.publish(committed.stream_w, committed.stream_h)) {
      ++frames;
      if (selected == OutputView::Stream)
        display.present(sent);
      published_document |= received_document;
      return;
    }
    retry_scheduled = true;
    CefRefPtr<Page> self(this);
    CefPostDelayedTask(TID_UI, new Action([self] {
                         self->retry_scheduled = false;
                         try {
                           self->publish();
                         } catch (const std::exception &e) {
                           self->error = e.what();
                           self->load_failed = true;
                         }
                       }),
                       std::max(1u, 1000u / fps));
  }
  void fallback(CefRefPtr<CefBrowser> original, std::string reason) {
    if (pixel || fallback_pending || stopping)
      return;
    fallback_pending = true;
    CefRefPtr<Page> self(this);
    CefPostTask(TID_UI, new Action([self, original, reason] {
                  if (self->stopping || !self->browser ||
                      !original->IsSame(self->browser))
                    return;
                  self->pixel = true;
                  self->received = false;
                  self->fallback_pending = false;
                  self->error = reason + ". Browser reloaded; page state may have reset.";
                  if (auto frame = original->GetMainFrame(); frame && frame->IsValid()) {
                    auto current = frame->GetURL().ToString();
                    if (!current.empty() && (current != "about:blank" || self->first_document_loaded))
                      self->url = std::move(current);
                  }
                  original->GetHost()->CloseBrowser(true);
                  try {
                    self->start();
                  } catch (const std::exception &e) {
                    self->error = e.what();
                    self->load_failed = true;
                  }
                }));
  }
  void apply_style() {
    if (browser && browser->GetMainFrame())
      browser->GetMainFrame()->ExecuteJavaScript(script, "about:blank", 0);
  }
  CefRefPtr<CefRenderHandler> GetRenderHandler() override { return this; }
  CefRefPtr<CefLifeSpanHandler> GetLifeSpanHandler() override { return this; }
  CefRefPtr<CefLoadHandler> GetLoadHandler() override { return this; }
  CefRefPtr<CefRequestHandler> GetRequestHandler() override { return this; }
  void OnRenderProcessTerminated(CefRefPtr<CefBrowser> b, TerminationStatus,
                                 int code, const CefString &) override {
    if (!stopping && browser && b->IsSame(browser)) {
      load_failed = true;
      error = "Chromium renderer exited (" + std::to_string(code) +
              "). Reload this source.";
    }
  }
  bool OnBeforePopup(CefRefPtr<CefBrowser>, CefRefPtr<CefFrame>, int,
                     const CefString &, const CefString &,
                     CefLifeSpanHandler::WindowOpenDisposition, bool, const CefPopupFeatures &,
                     CefWindowInfo &, CefRefPtr<CefClient> &,
                     CefBrowserSettings &, CefRefPtr<CefDictionaryValue> &,
                     bool *) override {
    return true;
  }
  std::deque<InputCommand> inputs;
  CefRefPtr<CefRegistration> input_observer;
  int pending_input = 0;
  std::shared_ptr<std::promise<void>> input_finished;
  void dispatch_input() {
    while (!pending_input && !inputs.empty() && browser && !stopping) {
      auto cmd = std::move(inputs.front());
      inputs.pop_front();
      input_finished = std::move(cmd.finished);
      auto value = CefParseJSON(cmd.params, JSON_PARSER_RFC);
      if (value && value->GetType() == VTYPE_DICTIONARY)
        pending_input = browser->GetHost()->ExecuteDevToolsMethod(
            0, input_method(cmd.kind), value->GetDictionary());
    }
  }
  void OnDevToolsMethodResult(CefRefPtr<CefBrowser> b, int id, bool,
                              const void *, size_t) override {
    if (browser && b->IsSame(browser) && pending_input == id) {
      if (input_finished)
        input_finished->set_value();
      input_finished.reset();
      pending_input = 0;
      dispatch_input();
    }
  }
  void OnDevToolsAgentDetached(CefRefPtr<CefBrowser> b) override {
    if (browser && b->IsSame(browser)) {
      pending_input = 0;
      inputs.clear();
    }
  }
  void OnAfterCreated(CefRefPtr<CefBrowser> b) override {
    input_observer = nullptr;
    inputs.clear();
    pending_input = 0;
    browser = b;
    ++open_browsers;
  }
  void OnBeforeClose(CefRefPtr<CefBrowser> b) override {
    if (browser && b->IsSame(browser)) {
      input_observer = nullptr;
      browser = nullptr;
    }
    --open_browsers;
  }
  void GetViewRect(CefRefPtr<CefBrowser>, CefRect &rect) override {
    rect = CefRect(0, 0, std::max(1, (int)std::round(width / scale)),
                   std::max(1, (int)std::round(height / scale)));
  }
  bool GetScreenInfo(CefRefPtr<CefBrowser> b, CefScreenInfo &info) override {
    info.device_scale_factor = scale;
    CefRect rect;
    GetViewRect(b, rect);
    info.rect = info.available_rect = rect;
    return true;
  }
  void OnLoadEnd(CefRefPtr<CefBrowser> b, CefRefPtr<CefFrame> f,
                 int http) override {
    if (!f->IsMain() || stopping || !browser || !b->IsSame(browser))
      return;
    load_failed = http >= 400;
    if (load_failed)
      error = "Page returned HTTP " + std::to_string(http);
    apply_style();
    first_document_loaded = true;
    b->GetHost()->Invalidate(PET_VIEW);
    arm_paint_watchdog();
  }
  uint64_t paint_watchdog = 0;
  void arm_paint_watchdog() {
    auto generation = ++paint_watchdog;
    if (pixel || stopping || holding || load_failed || !browser)
      return;
    CefRefPtr<Page> self(this);
    CefPostDelayedTask(TID_UI, new Action([self, b = browser, generation] {
                         if (generation == self->paint_watchdog &&
                             !self->stopping && !self->holding &&
                             !self->received && !self->load_failed &&
                             self->browser && b->IsSame(self->browser))
                           self->fallback(b, "Accelerated paint unavailable");
                       }),
                       3000);
  }
  void OnLoadError(CefRefPtr<CefBrowser> b, CefRefPtr<CefFrame> f,
                   ErrorCode code, const CefString &,
                   const CefString &) override {
    if (!stopping && browser && b->IsSame(browser) && f->IsMain() &&
        code != ERR_ABORTED) {
      load_failed = true;
      error = "Page load failed (" + std::to_string(code) + ")";
    }
  }
#ifdef URL2SPOUT_VERIFY
  void trace_repaint(const char *event) {
    if (GetEnvironmentVariableW(L"URL2SPOUT_TEST_TRACE_REPAINT", nullptr, 0))
      if (const wchar_t *profile = _wgetenv(L"URL2SPOUT_PROFILE"))
        std::ofstream(std::filesystem::path(profile) / "viewport-paint.tsv",
                      std::ios::app) << event << '\t' << width << '\t' << height << '\n';
  }
#endif
  template <typename F>
  void paint(CefRefPtr<CefBrowser> b, PaintElementType type, F copy) {
    if (stopping || !browser || !b->IsSame(browser) || type != PET_VIEW ||
        fallback_pending)
      return;
#ifdef URL2SPOUT_VERIFY
    if (GetEnvironmentVariableW(L"URL2SPOUT_TEST_HOLD_CAPTURES", nullptr, 0))
      return;
    if (!pixel &&
        GetEnvironmentVariableW(L"URL2SPOUT_TEST_NO_CEF_PAINT", nullptr, 0))
      return;
#endif
    try {
      graphics.update_browser(!retry_scheduled && !holding && !paused, [&] {
        copy();
        ++browser_frames;
#ifdef URL2SPOUT_VERIFY
        if (!received)
          trace_repaint("eligible");
#endif
        received = true;
        // Playing sources can show progressive paints. A source paused at
        // startup must wait for the loaded view invalidated in OnLoadEnd before
        // freezing.
        received_document = first_document_loaded;
        publish();
      });
      if (selected == OutputView::Browser)
        display.present(graphics.browser_frame());
    } catch (const std::exception &e) {
      error = e.what();
      if (!pixel)
        fallback(b, error);
      else
        load_failed = true;
    }
  }
  void OnPaint(CefRefPtr<CefBrowser> b, PaintElementType t, const RectList &,
               const void *data, int w, int h) override {
    if (!matches_view(w, h))
      return;
    paint(b, t, [&] {
      graphics.pixels(data, w, h);
      pixel = true;
    });
  }
  void OnAcceleratedPaint(CefRefPtr<CefBrowser> b, PaintElementType t,
                          const RectList &,
                          const CefAcceleratedPaintInfo &info) override {
    if (!matches_view(info.extra.visible_rect.width,
                      info.extra.visible_rect.height))
      return;
    paint(b, t, [&] {
      graphics.gpu(info.shared_texture_handle, info.extra.visible_rect.width,
                   info.extra.visible_rect.height);
    });
  }
  bool matches_view(int w, int h) {
    // Chromium rounds logical viewport dimensions before multiplying by DPR.
    auto matches = [this](unsigned target, int actual) {
      double extent = std::max(1.0, std::round(double(target) / scale)) * scale;
      return actual > 0 &&
             (actual == std::floor(extent) || actual == std::ceil(extent));
    };
    if (!matches(width, w) || !matches(height, h))
      return false;
#ifdef URL2SPOUT_VERIFY
    if (skip_resized_paint && holding) {
      skip_resized_paint = false;
      return false;
    }
#endif
    return true;
  }
  bool repaint_pending = false;
  unsigned repaint_budget = 0;
  void await_viewport_paint() {
    if (received || repaint_pending || !repaint_budget || stopping ||
        load_failed || !browser)
      return;
    // Both OSR paths can report a changed layout in the old-sized buffer.
    // Static content may produce no further damage. Retry only while this
    // viewport has no usable paint, with one queued task and a 3 s budget.
    CefRefPtr<Page> self(this);
    repaint_pending = CefPostDelayedTask(
        TID_UI, new Action([self] {
          self->repaint_pending = false;
          if (!self->received && self->repaint_budget && !self->stopping &&
              !self->load_failed && self->browser) {
#ifdef URL2SPOUT_VERIFY
            self->trace_repaint("retry");
#endif
            --self->repaint_budget;
            self->browser->GetHost()->Invalidate(PET_VIEW);
            self->await_viewport_paint();
          }
        }), 100);
  }
  void watch_viewport_paint() {
#ifdef URL2SPOUT_VERIFY
    if (!received)
      trace_repaint("viewport");
#endif
    repaint_budget = 30;
    await_viewport_paint();
  }
#ifdef URL2SPOUT_VERIFY
  bool skip_resized_paint = false;
#endif
  void viewport(unsigned w, unsigned h) {
#ifdef URL2SPOUT_VERIFY
    skip_resized_paint = holding &&
        GetEnvironmentVariableW(L"URL2SPOUT_TEST_DROP_CEF_RESIZED_PAINT", nullptr, 0);
#endif
    width = w;
    height = h;
    received = false;
    if (browser) {
      auto host = browser->GetHost();
      host->NotifyScreenInfoChanged();
      host->WasResized();
      host->Invalidate(PET_VIEW);
      watch_viewport_paint();
    }
  }
  void info(Stats &s) {
    s = {};
    s.frames = frames;
    s.browser_frames = browser_frames;
    s.path = pixel ? 2 : 1;
    s.failed = load_failed;
    strncpy_s(s.name, graphics.registered_name().c_str(), _TRUNCATE);
    strncpy_s(s.error, error.c_str(), _TRUNCATE);
  }

private:
  IMPLEMENT_REFCOUNTING(Page);
};
std::map<uint64_t, CefRefPtr<Page>> pages;
int open(uint64_t id, const Options *options, Stats *out) {
  try {
    on_ui([&] {
      if (pages.count(id))
        throw std::runtime_error("Source already active");
      CefRefPtr<Page> p = new Page(*options);
      p->start();
      pages[id] = p;
      p->info(*out);
    });
    return 1;
  } catch (const std::exception &e) {
    strncpy_s(out->error, e.what(), _TRUNCATE);
    return 0;
  }
}
void stop(Page &p) {
  p.stopping = true;
  p.display.detach();
  p.graphics.stop();
  if (p.browser)
    p.browser->GetHost()->CloseBrowser(true);
}
void close(uint64_t id) {
  placements.detach(id);
  offers.take(id);
  on_ui([=] {
    auto it = pages.find(id);
    if (it != pages.end()) {
      stop(*it->second);
      pages.erase(it);
    }
  });
}
void pause(uint64_t id, int value) {
  on_ui([=] {
    auto p = pages.at(id);
    p->paused = value != 0;
    if (!value && p->received) {
      try {
        p->publish();
      } catch (const std::exception &e) {
        p->error = e.what();
        p->load_failed = true;
      }
    }
  });
}
void reload(uint64_t id) {
  on_ui([=] {
    auto p = pages.at(id);
    if (p->browser) {
      p->error.clear();
      p->load_failed = false;
      p->browser->ReloadIgnoreCache();
    }
  });
}
int navigate(uint64_t id, const char *url) {
  try {
    return on_ui([=] {
      auto p = pages.at(id);
      if (!p->browser || p->stopping)
        return 0;
      auto frame = p->browser->GetMainFrame();
      if (!frame || !frame->IsValid())
        return 0;
      frame->LoadURL(url);
      p->url = url;
      p->error.clear();
      p->load_failed = false;
      return 1;
    });
  } catch (...) {
    return 0;
  }
}
void style(uint64_t id, const char *js) {
  on_ui([=] {
    auto p = pages.at(id);
    p->script = js;
    p->apply_style();
  });
}
void resize(uint64_t id, OutputSizes sizes, unsigned fps, float scale) {
  on_ui([=] {
    auto p = pages.at(id);
    const bool viewport_changed = p->width != sizes.browser_w ||
                                  p->height != sizes.browser_h ||
                                  p->scale != scale;
    const bool stream_changed = sizes.stream_w != p->committed.stream_w ||
                                sizes.stream_h != p->committed.stream_h;
    p->committed = sizes;
    if (p->browser && fps != p->fps)
      p->browser->GetHost()->SetWindowlessFrameRate(fps);
    p->fps = fps;
    p->scale = scale;
    try {
      if (viewport_changed)
        p->viewport(sizes.browser_w, sizes.browser_h);
      else if (stream_changed)
        p->publish();
    } catch (const std::exception &e) {
      p->error = e.what();
      p->load_failed = true;
    }
  });
}
void begin_resize(uint64_t id) {
  offers.take(id);
  on_ui([=] {
    if (auto it = pages.find(id); it != pages.end())
      it->second->holding = true;
  });
}
void offer_viewport(uint64_t id, unsigned w, unsigned h, float scale) {
  if (!offers.put(id, {w, h, scale}))
    return;
  if (!CefPostTask(TID_UI, new Action([id] {
                     auto size = offers.take(id);
                     auto it = pages.find(id);
                     if (size && it != pages.end() && it->second->holding) {
                       it->second->offered = true;
                       it->second->scale = size->scale;
                       it->second->viewport(size->width, size->height);
                     }
                   })))
    offers.take(id);
}
void end_resize(uint64_t id, OutputSizes sizes, float scale, int commit) {
  offers.take(id);
  on_ui([=] {
    auto it = pages.find(id);
    if (it == pages.end() || !it->second->holding)
      return;
    auto p = it->second;
    if (commit)
      p->committed = sizes;
    const auto final = p->committed;
    p->holding = false;
    bool scale_changed = p->scale != scale;
    p->scale = scale;
    if (scale_changed || p->offered || p->width != final.browser_w ||
        p->height != final.browser_h) {
      p->offered = false;
      p->viewport(final.browser_w, final.browser_h);
    } else {
      try {
        p->publish();
      } catch (const std::exception &e) {
        p->error = e.what();
        p->load_failed = true;
      }
    }
    p->arm_paint_watchdog();
  });
}
void stats(uint64_t id, Stats *out) {
  on_ui([=] { pages.at(id)->info(*out); });
}
int preview(uint64_t id, OutputView view, unsigned w, unsigned h,
            uint8_t *out) {
  try {
    return on_ui(
        [=] { return pages.at(id)->graphics.preview(view, w, h, out); });
  } catch (const std::exception &) {
    return 0;
  }
}
int place_preview(uint64_t id, intptr_t hwnd, Api::Placement placement) {
  placements.detach(id);
  try {
    auto attached = on_ui([=] {
      auto p = pages.at(id);
      bool ok = p->graphics.with_preview(placement.view, [&](auto *image) {
        return p->display.attach(hwnd, placement, p->graphics.capture_device(),
                                 image);
      });
      if (ok)
        p->selected = placement.view;
      return ok;
    });
    if (attached)
      placements.attach(id, placement.view);
    return attached;
  } catch (...) {
    return 0;
  }
}
int move_preview(uint64_t id, Api::Placement placement) {
  const auto result = placements.put(id, placement);
  if (result != PreviewMoves::post)
    return result == PreviewMoves::queued;
  if (CefPostTask(TID_UI, new Action([id] {
                    auto p = placements.take(id);
                    auto it = pages.find(id);
                    if (p && it != pages.end()) {
                      auto &page = *it->second;
                      if (page.selected == p->view)
                        page.display.place(*p);
                    }
                  })))
    return 1;
  placements.take(id);
  return 0;
}
void detach_preview(uint64_t id) {
  placements.detach(id);
  on_ui([=] {
    if (auto it = pages.find(id); it != pages.end())
      it->second->display.detach();
  });
}
void page_input(uint64_t id, InputKind kind, const char *params) {
  submit_input(kind, params, [&](InputCommand cmd) {
    on_ui([&] {
      auto it = pages.find(id);
      if (it == pages.end() || !it->second->browser)
        return;
      auto p = it->second;
      if (!p->input_observer)
        p->input_observer =
            p->browser->GetHost()->AddDevToolsMessageObserver(p);
      p->inputs.push_back(std::move(cmd));
      p->dispatch_input();
    });
  });
}
class CacheDone final : public CefCompletionCallback {
public:
  std::promise<void> promise;
  void OnComplete() override { promise.set_value(); }

private:
  IMPLEMENT_REFCOUNTING(CacheDone);
};
int clear_cache() {
  CefRefPtr<CacheDone> done = new CacheDone;
  auto result = done->promise.get_future();
  on_ui(
      [done] { CefRequestContext::GetGlobalContext()->ClearHttpCache(done); });
  return result.wait_for(std::chrono::seconds(10)) == std::future_status::ready;
}
} // namespace
extern const Api browser_api = {
    open,         close,          pause,      reload,        style,
    resize,       stats,          preview,    clear_cache,   navigate,
    begin_resize, offer_viewport, end_resize, place_preview, detach_preview,
    move_preview, page_input};
void close_all_browsers() {
  on_ui([] {
    for (auto &item : pages)
      stop(*item.second);
    pages.clear();
  });
  while (open_browsers.load() > 0)
    std::this_thread::sleep_for(std::chrono::milliseconds(5));
}
