#pragma once
#include <cstdint>
#include <map>
#include <mutex>
#include <optional>
#include <utility>

// Only viewport offers are replaceable. Begin and End run synchronously on
// the browser thread. An already posted callback becomes a no-op after clear.
class ViewportOffers {
  using Size = std::pair<unsigned, unsigned>;
  std::mutex mutex;
  std::map<uint64_t, Size> pending;

public:
  bool put(uint64_t id, unsigned w, unsigned h) {
    std::lock_guard guard(mutex);
    return pending.insert_or_assign(id, Size{w, h}).second;
  }
  std::optional<Size> take(uint64_t id) {
    std::lock_guard guard(mutex);
    auto entry = pending.extract(id);
    if (entry.empty())
      return {};
    return entry.mapped();
  }
};
