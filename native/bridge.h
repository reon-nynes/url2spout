#pragma once
#include <cstdint>
struct Options {
  const char *url, *name, *style_script;
  uint32_t width, height, fps;
  float scale;
  int pixel;
};
struct Stats {
  uint64_t frames;
  int path, failed;
  char name[256], error[512];
};
struct Api {
  int (*open)(uint64_t, const Options *, Stats *);
  void (*close)(uint64_t);
  void (*pause)(uint64_t, int);
  void (*reload)(uint64_t);
  void (*style)(uint64_t, const char *);
  void (*resize)(uint64_t, uint32_t, uint32_t, uint32_t, float);
  void (*stats)(uint64_t, Stats *);
  int (*preview)(uint64_t, uint32_t, uint32_t, uint8_t *);
  int (*clear_cache)();
  int (*navigate)(uint64_t, const char *);
  void (*begin_resize)(uint64_t);
  void (*offer_viewport)(uint64_t, uint32_t, uint32_t);
  void (*end_resize)(uint64_t, uint32_t, uint32_t, int);
};
