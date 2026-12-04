#pragma once
#include "bridge.h"
#include <memory>
struct ID3D11Device;
struct ID3D11Texture2D;

// All operations run on CEF's UI thread, which also owns the frame texture.
class PreviewSurface {
  struct State;
  std::unique_ptr<State> state;

public:
  PreviewSurface();
  ~PreviewSurface();
  bool attach(intptr_t hwnd, Api::Placement placement, ID3D11Device *device,
              ID3D11Texture2D *frame) noexcept;
  void present(ID3D11Texture2D *frame) noexcept;
  void place(Api::Placement placement) noexcept;
  void detach() noexcept;
};
