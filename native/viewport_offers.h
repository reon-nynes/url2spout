#pragma once
#include <cstdint>
#include <map>
#include <mutex>
#include <optional>
#include <utility>

// Keep only the newest unsent value for a source. Removing it turns an
// already posted callback into a no-op unless a newer value is available.
template <class Value> class LatestOffers {
  std::mutex mutex;
  std::map<uint64_t, Value> pending;

public:
  bool put(uint64_t id, Value value) {
    std::lock_guard guard(mutex);
    return pending.insert_or_assign(id, std::move(value)).second;
  }
  std::optional<Value> take(uint64_t id) {
    std::lock_guard guard(mutex);
    auto entry = pending.extract(id);
    if (entry.empty())
      return {};
    return entry.mapped();
  }
};

struct ViewportOffer { unsigned width, height; float scale; };

using ViewportOffers = LatestOffers<ViewportOffer>;
