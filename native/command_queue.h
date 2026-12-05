#pragma once
#include <deque>
#include <functional>
#include <mutex>
#include <utility>

class CommandQueue {
  std::mutex mutex;
  std::deque<std::function<void()>> pending;

public:
  template <class Wake> bool post(std::function<void()> fn, Wake wake) {
    std::lock_guard lock(mutex);
    pending.push_back(std::move(fn));
    if (wake())
      return true;
    pending.pop_back();
    return false;
  }
  void dispatch() {
    std::function<void()> fn;
    {
      std::lock_guard lock(mutex);
      if (pending.empty())
        return;
      fn = std::move(pending.front());
      pending.pop_front();
    }
    fn();
  }
};
