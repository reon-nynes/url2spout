#include "bridge.h"
#include "include/cef_app.h"
#include "include/cef_sandbox_win.h"
#include <cstdlib>
#include <filesystem>
extern const Api browser_api;
void close_all_browsers();

namespace fs = std::filesystem;
extern "C" CEF_BOOTSTRAP_EXPORT int RunWinMain(HINSTANCE instance, LPTSTR, int,
                                               void *sandbox,
                                               cef_version_info_t *) {
  CefMainArgs args(instance);
  int child = CefExecuteProcess(args, nullptr, sandbox);
  if (child >= 0)
    return child;
  auto override_path = _wgetenv(L"URL2SPOUT_PROFILE");
  fs::path root = override_path
                      ? fs::path(override_path)
                      : fs::path(_wgetenv(L"LOCALAPPDATA")) / L"url2spout";
  std::error_code ec;
  fs::create_directories(root, ec);
  if (ec)
    return 2;
  CefSettings settings;
  settings.multi_threaded_message_loop = true;
  settings.windowless_rendering_enabled = true;
  settings.log_severity = LOGSEVERITY_DISABLE;
  CefString(&settings.root_cache_path) = (root / L"Chromium").wstring();
  CefString(&settings.cache_path) = (root / L"Chromium" / L"Default").wstring();
  if (!CefInitialize(args, settings, nullptr, sandbox))
    return 3;
  wchar_t exe[32768]{};
  GetModuleFileNameW(nullptr, exe, 32768);
  auto dll = fs::path(exe).parent_path() / L"url2spout_ui.dll";
  HMODULE ui = LoadLibraryW(dll.c_str());
  using Run = int (*)(const Api *);
  auto run =
      ui ? reinterpret_cast<Run>(GetProcAddress(ui, "url2spout_run_v6")) : nullptr;
  int rc = run ? run(&browser_api) : 4;
  if (!run)
    MessageBoxW(nullptr, L"Could not load the Rust UI library.", L"url2spout",
                MB_ICONERROR);
  close_all_browsers();
  CefShutdown();
  return rc;
}
