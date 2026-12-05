#pragma once
#include <cstdint>
enum class OutputView : uint32_t { Browser = 0, Stream = 1 };
struct OutputSizes {
  uint32_t browser_w, browser_h, stream_w, stream_h;
};
struct Options {
  const char *url, *name, *style_script;
  OutputSizes sizes;
  uint32_t fps;
  float scale;
  int pixel;
};
struct Stats {
  uint64_t frames, browser_frames;
  int path, failed;
  char name[256], error[512];
};
// Physical pixels relative to the presentation HWND client origin.
struct PreviewRect {
  int32_t left, top, right, bottom;
};
enum class InputKind : uint32_t { Focus, Mouse, Key, Text, Blur };
struct Api {
  int (*open)(uint64_t, const Options *, Stats *);
  void (*close)(uint64_t);
  void (*pause)(uint64_t, int);
  void (*reload)(uint64_t);
  void (*style)(uint64_t, const char *);
  void (*resize)(uint64_t, OutputSizes, uint32_t, float);
  void (*stats)(uint64_t, Stats *);
  int (*preview)(uint64_t, OutputView, uint32_t, uint32_t, uint8_t *);
  int (*clear_cache)();
  int (*navigate)(uint64_t, const char *);
  void (*begin_resize)(uint64_t);
  void (*offer_viewport)(uint64_t, uint32_t, uint32_t, float);
  void (*end_resize)(uint64_t, OutputSizes, float, int);
  struct Placement {
    OutputView view;
    PreviewRect panel, clip;
    float pixels_per_point;
    uint8_t handle_colors[2][4]; // RGBA fill and outline from the UI theme.
  };
  int (*place_preview)(uint64_t, intptr_t, Placement);
  void (*detach_preview)(uint64_t);
  // Geometry only. A view change must use synchronous place_preview.
  int (*move_preview)(uint64_t, Placement);
  void (*page_input)(uint64_t, InputKind, const char *params);
};
