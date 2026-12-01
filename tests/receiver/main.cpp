#include "SpoutDX.h"
#include <chrono>
#include <cstdio>
#include <thread>
#include <vector>

int main(int argc, char **argv) {
  if (argc < 2 || argc > 3)
    return 2;
  spoutDX receiver;
  receiver.SetReceiverName(argv[1]);
  if (!receiver.OpenDirectX11())
    return 3;
  if (argc == 3) {
    const int seconds = std::stoi(argv[2]);
    auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(20);
    while (!receiver.ReceiveTexture() || receiver.GetSenderWidth() == 0) {
      receiver.IsUpdated();
      if (std::chrono::steady_clock::now() >= deadline)
        return 4;
      std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
    receiver.IsUpdated();
    auto start = std::chrono::steady_clock::now();
    long initial = receiver.GetSenderFrame(), observed = 0;
    while (std::chrono::steady_clock::now() - start <
           std::chrono::seconds(seconds)) {
      if (!receiver.ReceiveTexture())
        return 5;
      receiver.IsUpdated();
      if (receiver.IsFrameNew())
        ++observed;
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
