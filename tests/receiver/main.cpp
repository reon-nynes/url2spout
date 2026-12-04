#include "SpoutDX.h"
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <thread>
#include <vector>

int main(int argc, char **argv) {
  if (argc < 2 || argc > 3)
    return 2;
  spoutDX receiver;
  receiver.SetReceiverName(argv[1]);
  if (!receiver.OpenDirectX11())
    return 3;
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
