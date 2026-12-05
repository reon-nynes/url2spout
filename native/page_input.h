#pragma once
#include "bridge.h"
#include <chrono>
#include <deque>
#include <future>
#include <memory>
#include <string>

// The ABI has no arbitrary protocol-method or script entry point.
inline const char *input_method(InputKind kind) {
  switch (kind) {
  case InputKind::Blur:
  case InputKind::Focus:
    return "Emulation.setFocusEmulationEnabled";
  case InputKind::Mouse:
    return "Input.dispatchMouseEvent";
  case InputKind::Key:
    return "Input.dispatchKeyEvent";
  case InputKind::Text:
    return "Input.insertText";
  }
  return nullptr;
}
struct InputCommand {
  InputKind kind;
  std::string params;
  std::shared_ptr<std::promise<void>> finished;
};

// Ordinary events return after enqueue. Before a controller is stopped or
// reused, give its final blur and all preceding releases time to complete.
// Never let an unresponsive renderer indefinitely block the desktop thread.
template <class Enqueue>
void submit_input(InputKind kind, const char *params, Enqueue enqueue) {
  if (!input_method(kind) || !params)
    return;
  InputCommand cmd{kind, params, {}};
  std::future<void> finished;
  if (kind == InputKind::Blur) {
    cmd.finished = std::make_shared<std::promise<void>>();
    finished = cmd.finished->get_future();
  }
  enqueue(std::move(cmd));
  if (finished.valid())
    finished.wait_for(std::chrono::milliseconds(300));
}
