#include "SpoutDX.h"
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <thread>
#include <vector>

// One fixed-name receiver stays connected through every phase, including
// resize.
static int live(spoutDX &r, const char *name) {
  using namespace std::chrono;
  using clock = steady_clock;
  const std::filesystem::path dir(std::getenv("URL2SPOUT_PROFILE"));
  auto exists = [&](const char *f) { return std::filesystem::exists(dir / f); };
  auto mark = [&](const char *f) { std::ofstream(dir / f).put('1'); };
  std::ofstream log(dir / "live-receiver.csv");
  log << "ms,name,width,height,frame,marker,phase\n";
  std::vector<unsigned char> pixels(800 * 450 * 4);
  int phase = 0, first = -1, frozen_marker = -1;
  long frozen = -1;
  // ReceiveImage maps its previous staging copy. Drain two copies after
  // a publication barrier before taking the pixel baseline.
  int drain = 2;
  auto observed = clock::now(), start = observed;
  const auto mutex_name = std::string(name) + "_SpoutAccessMutex";
  HANDLE lock = nullptr;
  while (clock::now() - start < seconds(40)) {
    unsigned w = r.GetSenderWidth() == 500 ? 500 : 800;
    bool received = r.ReceiveImage(pixels.data(), w, 450, false, false);
    bool updated = r.IsUpdated();
    if (phase && (!received || r.GetSenderIndex(name) < 0 ||
                  std::string(r.GetSenderName()) != name))
      return 21;
    if (updated && phase &&
        !((phase == 3 || phase == 7) && r.GetSenderWidth() == 500) &&
        !((phase == 6 || phase == 9) && r.GetSenderWidth() == 800))
      return 22;
    if (received && !updated && w == r.GetSenderWidth() &&
        r.GetSenderHeight() == 450) {
      long frame = r.GetSenderFrame();
      auto *swatch = pixels.data() + 4 * (w * 4 + 4);
      int marker = pixels[4 * (w * 4 + 68)];
      bool clear = pixels[4 * (w * 4 + 45) + 3] == 0;
      bool wide = clear && swatch[1] == 255 && swatch[3] == 255 && w == 800;
      bool narrow = clear && swatch[0] == 255 && swatch[3] == 255 && w == 500;
      // Spout's first staging read after a handle change can be empty. Once
      // opaque content arrives the breakpoint color must match its texture.
      if (phase && swatch[3] == 255 && !wide && !narrow)
        return 32;
      log << duration_cast<milliseconds>(clock::now() - start).count() << ','
          << r.GetSenderName() << ',' << w << ",450," << frame << ',' << marker
          << ',' << phase << std::endl;
      if (!phase && wide) {
        if (first < 0)
          first = marker;
        else if (marker != first) {
          mark("live-attached");
          phase = 1;
        }
      }
      if (phase == 1 && exists("live-arm")) {
        if (!wide)
          return 23;
        if (frozen < 0 && drain > 0) {
          --drain;
          continue;
        }
        if (frozen < 0) {
          frozen = frame;
          frozen_marker = marker;
          observed = clock::now();
          mark("live-armed");
        }
        if (frozen != frame || frozen_marker != marker)
          return 24;
        if (exists("live-hold") &&
            clock::now() - observed > milliseconds(400)) {
          lock = OpenMutexA(SYNCHRONIZE | MUTEX_MODIFY_STATE, FALSE,
                            mutex_name.c_str());
          if (!lock || WaitForSingleObject(lock, 1000) != WAIT_OBJECT_0)
            return 25;
          mark("live-locked");
          phase = 2;
        }
      }
      if (phase == 2 && exists("live-ended")) {
        if (!wide || frame != frozen)
          return 26;
        if (!exists("live-unlocking")) {
          std::this_thread::sleep_for(milliseconds(350));
          mark("live-unlocking");
        }
        if (exists("live-unlock")) {
          ReleaseMutex(lock);
          CloseHandle(lock);
          phase = 3;
          first = -1;
        }
      }
      if (phase == 3 && narrow) {
        if (first < 0)
          first = marker;
        else if (marker != first) {
          mark("live-small");
          phase = 4;
          frozen = -1;
          drain = 2;
        }
      }
      if (phase == 4 && exists("live-paused")) {
        if (!narrow)
          return 27;
        if (frozen < 0 && drain > 0) {
          --drain;
          continue;
        }
        if (frozen < 0) {
          frozen = frame;
          frozen_marker = marker;
          observed = clock::now();
        }
        if (frozen != frame || frozen_marker != marker)
          return 28;
        if (clock::now() - observed > milliseconds(400)) {
          mark("live-frozen");
          phase = 5;
        }
      }
      if (phase == 5 && narrow &&
          (frame > frozen || !r.IsFrameCountEnabled()) &&
          marker != frozen_marker) {
        mark("live-resumed");
        phase = 6;
      }
      if (phase == 6 && wide) {
        mark("live-undo");
        phase = 7;
      }
      if (phase == 7 && narrow) {
        mark("live-redo");
        phase = 8;
        frozen = -1;
        drain = 2;
      }
      if (phase == 8 && exists("live-paused-commit")) {
        if (!narrow)
          return 30;
        if (frozen < 0 && drain > 0) {
          --drain;
          continue;
        }
        if (frozen < 0) {
          frozen = frame;
          frozen_marker = marker;
          observed = clock::now();
        }
        if (frame != frozen || marker != frozen_marker)
          return 31;
        if (clock::now() - observed > milliseconds(400)) {
          mark("live-old-size");
          phase = 9;
          first = -1;
        }
      }
      if (phase == 9 && wide) {
        if (first < 0)
          first = marker;
        else if (marker != first) {
          mark("live-complete");
          return 0;
        }
      }
    }
    std::this_thread::sleep_for(milliseconds(10));
  }
  return 29;
}
int main(int argc, char **argv) {
  if (argc < 2 || argc > 3)
    return 2;
  spoutDX receiver;
  receiver.SetReceiverName(argv[1]);
  if (!receiver.OpenDirectX11())
    return 3;
  if (argc == 3 && std::string(argv[2]).starts_with("dual-")) {
    const std::string phase = argv[2];
    bool square = phase == "dual-square" || phase == "dual-resumed" ||
                  phase == "dual-seam";
    unsigned w = square ? 1080 : 640, h = square ? 1080 : 480;
    std::vector<unsigned char> image(w * h * 4);
    auto end = std::chrono::steady_clock::now() + std::chrono::seconds(5);
    while (std::chrono::steady_clock::now() < end) {
      if (receiver.ReceiveImage(image.data(), w, h, false, false) &&
          !receiver.IsUpdated() && receiver.GetSenderWidth() == w &&
          receiver.GetSenderHeight() == h) {
        auto sample = [&](unsigned x, unsigned y, int r, int g, int b, int a) {
          auto *p = &image[4 * (y * w + x)];
          return abs(p[0] - b) <= 1 && abs(p[1] - g) <= 1 &&
                 abs(p[2] - r) <= 1 && abs(p[3] - a) <= 1;
        };
        bool cyan = phase == "dual-resumed" || phase == "dual-clicked";
        if (sample(w / 10, h / 10, cyan ? 0 : 255, cyan ? 255 : 0,
                   cyan ? 255 : 0, 255) &&
            sample(w * 9 / 10, h / 10, 0, 255, 0, 255) &&
            sample(w / 10, h * 9 / 10, 0, 0, 255, 255) &&
            sample(w * 9 / 10, h * 9 / 10, 128, 128, 0, 128) &&
            sample(w / 2, h / 2, 0, 0, 0, 0)) {
          if (phase == "dual-seam") {
            // Scan through both preview-band joins and all the way to the
            // first and last texture rows, including premultiplied alpha.
            for (unsigned y = 0; y < h / 6; ++y) {
              if (!sample(w / 10, y, 255, 0, 0, 255) ||
                  !sample(w * 9 / 10, y, 0, 255, 0, 255) ||
                  !sample(w / 10, h - 1 - y, 0, 0, 255, 255) ||
                  !sample(w * 9 / 10, h - 1 - y, 128, 128, 0, 128) ||
                  !sample(w / 2, y, 0, 0, 0, 0) ||
                  !sample(w / 2, h - 1 - y, 0, 0, 0, 0)) {
                std::fprintf(stderr, "Unexpected four-corner texture row at edge offset %u\n", y);
                return 45;
              }
            }
          }
          // With the static fixture, entering Pointer may change every local
          // control and still must leave every byte of the live texture alone.
          if (phase == "dual-pointer-before" || phase == "dual-pointer-active") {
            const auto file = std::filesystem::path(std::getenv("URL2SPOUT_PROFILE")) / "pointer-baseline.bgra";
            if (phase == "dual-pointer-before") {
              std::ofstream out(file, std::ios::binary);
              out.write(reinterpret_cast<const char *>(image.data()), image.size());
              return out ? 0 : 44;
            }
            std::vector<unsigned char> baseline(image.size());
            std::ifstream input(file, std::ios::binary);
            if (!input.read(reinterpret_cast<char *>(baseline.data()), baseline.size()) || baseline != image)
              return 44;
          }
          return 0;
        }
      }
      std::this_thread::sleep_for(std::chrono::milliseconds(15));
    }
    std::fprintf(
        stderr, "%s expected %ux%u full static frame, received %ux%u\n",
        argv[2], w, h, receiver.GetSenderWidth(), receiver.GetSenderHeight());
    return 43;
  }
  if (argc == 3 && std::string(argv[2]) == "panel") {
    // Keep a single named subscriber connected for the entire desktop test.
    const std::filesystem::path dir(std::getenv("URL2SPOUT_PROFILE"));
    std::ofstream log(dir / "panel-receiver.csv");
    bool connected = false;
    std::vector<unsigned char> image;
    auto start = std::chrono::steady_clock::now();
    while (!std::filesystem::exists(dir / "panel-finished") &&
           std::chrono::steady_clock::now() - start <
               std::chrono::seconds(90)) {
      auto w = receiver.GetSenderWidth(), h = receiver.GetSenderHeight();
      if (!w || !h) {
        w = 16;
        h = 16;
      }
      image.resize(size_t(w) * h * 4);
      bool ok = receiver.ReceiveImage(image.data(), w, h, false, false);
      bool updated = receiver.IsUpdated();
      if (connected && (!ok || receiver.GetSenderIndex(argv[1]) < 0 ||
                        std::string(receiver.GetSenderName()) != argv[1]))
        return 42;
      if (ok && !updated && w == receiver.GetSenderWidth() &&
          h == receiver.GetSenderHeight()) {
        auto *pixel = &image[4 * (w * (h / 2) + w / 2)];
        LARGE_INTEGER sample_time;
        QueryPerformanceCounter(&sample_time);
        log << w << ',' << h << ',' << receiver.GetSenderFrame() << ','
            << int(pixel[0]) << ',' << int(pixel[1]) << ',' << int(pixel[2])
            << ',' << sample_time.QuadPart << std::endl;
        connected = true;
      }
      std::this_thread::sleep_for(std::chrono::milliseconds(35));
    }
    return connected ? 0 : 41;
  }
  if (argc == 3 && std::string(argv[2]) == "live")
    return live(receiver, argv[1]);
  if (argc == 3 && std::string(argv[2]) == "navigation") {
    const std::filesystem::path profile(std::getenv("URL2SPOUT_PROFILE"));
    std::vector<unsigned char> pixels(1920 * 1080 * 4);
    unsigned phase = 0;
    const char *markers[] = {"nav-attached", "nav-edited", "nav-restored",
                             "nav-paused-edited", "nav-paused-restored", "nav-resumed"};
    const char *pause_requests[] = {"nav-pause-edit", "nav-pause-undo"};
    std::chrono::steady_clock::time_point pause_observed{};
    bool saw_resumed_red = false, saw_resumed_blue = false;
    auto limit = std::chrono::steady_clock::now() + std::chrono::seconds(25);
    while (std::chrono::steady_clock::now() < limit) {
      bool received = receiver.ReceiveImage(pixels.data(), 1920, 1080, false, false);
      bool updated = receiver.IsUpdated();
      if (phase && (!received || updated || receiver.GetSenderIndex(argv[1]) < 0))
        return 9;
      if (received && !updated && std::string(receiver.GetSenderName()) == argv[1]) {
        auto *p = pixels.data() + 4 * (1920 * 4 + 4);
        bool red = phase == 1;
        bool expected_color = p[0] == 0 && p[1] == (red ? 0 : 255) &&
                              p[2] == (red ? 255 : 0) && p[3] == 255;
        bool advance = expected_color;
        if (phase == 3 || phase == 4) {
          advance = false;
          if (std::filesystem::exists(profile / pause_requests[phase - 3])) {
            const auto now = std::chrono::steady_clock::now();
            if (pause_observed == std::chrono::steady_clock::time_point{}) {
              pause_observed = now;
            }
            if (!expected_color)
              return 11;
            advance = now - pause_observed >= std::chrono::milliseconds(400);
          }
        } else if (phase == 5) {
          const auto *motion = pixels.data() + 4 * (1920 * 4 + 68);
          if (expected_color && motion[1] == 0 && motion[3] == 255) {
            saw_resumed_red |= motion[0] == 0 && motion[2] == 255;
            saw_resumed_blue |= motion[0] == 255 && motion[2] == 0;
          }
          advance = saw_resumed_red && saw_resumed_blue;
        }
        if (advance) {
          std::ofstream(profile / markers[phase]).put('1');
          pause_observed = {};
          if (++phase == 6)
            return 0;
        }
      }
      std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
    return 10;
  }
  if (argc == 3 && std::string(argv[2])=="absent") return receiver.GetSenderIndex(argv[1])<0 ? 0 : 8;
  if (argc == 3 && (std::string(argv[2]) == "green" || std::string(argv[2])=="resized")) {
    bool resized=std::string(argv[2])=="resized";
    unsigned w=resized?721:1920,h=resized?1279:1080;
    std::vector<unsigned char> bytes(w*h*4);
    auto limit = std::chrono::steady_clock::now() + std::chrono::seconds(5);
    while (std::chrono::steady_clock::now() < limit) {
      if (receiver.ReceiveImage(bytes.data(), w,h, false, false) &&
          !receiver.IsUpdated()) {
        if(receiver.GetSenderWidth()!=w || receiver.GetSenderHeight()!=h) continue;
        auto *p = bytes.data() + 4*((h/2)*w+w/2);
        if (p[0] == (resized?255:0) && p[1] == (resized?0:255) && p[2] == 0 && p[3] == 255)
          return 0;
      }
      std::this_thread::sleep_for(std::chrono::milliseconds(15));
    }
    return 7;
  }
  if (argc == 3) {
    const int seconds = std::stoi(argv[2]);
    auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(20);
    std::vector<unsigned char> samples(1920 * 1080 * 4);
    while (!receiver.ReceiveImage(samples.data(), 1920, 1080, false, false) ||
           receiver.GetSenderWidth() == 0) {
      receiver.IsUpdated();
      if (std::chrono::steady_clock::now() >= deadline)
        return 4;
      std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
    receiver.IsUpdated();
    auto start = std::chrono::steady_clock::now();
    long initial = receiver.GetSenderFrame(), observed = 0;
    int last = -1;
    while (std::chrono::steady_clock::now() - start <
           std::chrono::seconds(seconds)) {
      if (!receiver.ReceiveImage(samples.data(), 1920, 1080, false, false))
        return 5;
      receiver.IsUpdated();
      int marker = samples[4 * (1920 * 4 + 68)];
      if (last >= 0 && marker != last)
        ++observed;
      last = marker;
      std::this_thread::sleep_for(std::chrono::milliseconds(4));
    }
    std::printf("{\"name\":\"%s\",\"width\":%u,\"height\":%u,\"sent\":%ld,"
                "\"received\":%ld,\"seconds\":%d}\n",
                receiver.GetSenderName(), receiver.GetSenderWidth(),
                receiver.GetSenderHeight(), receiver.GetSenderFrame() - initial,
                observed, seconds);
    return observed > 0 ? 0 : 6;
  }
  std::vector<unsigned char> bgra(1920 * 1080 * 4);
  int first_marker = -1;
  auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(25);
  while (std::chrono::steady_clock::now() < deadline) {
    if (receiver.ReceiveImage(bgra.data(), 1920, 1080, false, false) &&
        !receiver.IsUpdated() && receiver.GetSenderWidth() == 1920 &&
        receiver.GetSenderHeight() == 1080 &&
        std::string(receiver.GetSenderName()) == argv[1]) {
      auto *row = bgra.data() + 1920 * 4 * 4;
      auto *red = row + 4 * 4;
      auto *blue = row + 20 * 4;
      auto *half = row + 36 * 4;
      auto *clear = row + 52 * 4;
      if (red[2] == 255 && red[0] == 0 && red[3] == 255 && blue[0] == 255 &&
          blue[2] == 0 && clear[3] == 0 && half[3] >= 126 && half[3] <= 129 &&
          half[2] >= 126 && half[2] <= 129) {
        auto marker = row[68 * 4];
        if (first_marker < 0)
          first_marker = marker;
        if (marker != first_marker) {
          std::printf(
              "PASS %s: 1920x1080 BGRA, premultiplied alpha, animation\n",
              argv[1]);
          return 0;
        }
      }
    }
    std::this_thread::sleep_for(std::chrono::milliseconds(13));
  }
  std::fprintf(stderr,
               "Timed out waiting for expected pixels and motion in %s\n",
               argv[1]);
  return 1;
}
