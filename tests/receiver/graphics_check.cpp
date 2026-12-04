#include "graphics.h"
#include <cstdio>
int main() {
  for (bool scaled : {false, true}) {
    Graphics gpu("Url2spoutGraphicsCheck-" +
                 std::to_string(GetCurrentProcessId()));
    unsigned char bgra[16 * 16 * 4]{};
    for (int i = 0; i < 5; ++i) {
      bgra[0] = static_cast<unsigned char>(i);
      gpu.pixels(bgra, 16, 16);
      if (!gpu.publish(scaled ? 32 : 16, 16))
        return 2;
    }
    if (gpu.allocations != (scaled ? 2 : 1) || gpu.full_copies) {
      std::fprintf(stderr,
                   "Hidden %s publication allocated %u textures and issued %u "
                   "private full copies\n",
                   scaled ? "scaled" : "native", gpu.allocations,
                   gpu.full_copies);
      return 1;
    }
  }
  std::puts("PASS hidden publication GPU allocation and copy counts");
}
