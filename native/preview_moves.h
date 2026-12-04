#pragma once
#include "bridge.h"
#include <map>
#include <mutex>
#include <optional>

// Only a successful synchronous attachment may select the frame source.
// Drag geometry is coalesced without waiting for the browser thread.
class PreviewMoves {
  struct Slot {
    OutputView view;
    std::optional<Api::Placement> pending;
  };
  std::mutex mutex;
  std::map<uint64_t, Slot> slots;

public:
  enum Result { reject, queued, post };
  void attach(uint64_t id, OutputView view) {
    std::lock_guard guard(mutex);
    slots.insert_or_assign(id, Slot{view, {}});
  }
  void detach(uint64_t id) {
    std::lock_guard guard(mutex);
    slots.erase(id);
  }
  Result put(uint64_t id, Api::Placement p) {
    std::lock_guard guard(mutex);
    auto it = slots.find(id);
    if (it == slots.end() || it->second.view != p.view)
      return reject;
    auto &pending = it->second.pending;
    auto result = pending ? queued : post;
    pending = p;
    return result;
  }
  std::optional<Api::Placement> take(uint64_t id) {
    std::lock_guard guard(mutex);
    auto it = slots.find(id);
    if (it == slots.end())
      return {};
    auto pending = it->second.pending;
    it->second.pending.reset();
    return pending;
  }
};
