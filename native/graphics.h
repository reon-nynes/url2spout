#pragma once
#include "SpoutDX.h"
#include "bridge.h"
// Spout includes windowsx.h. Its window traversal macros collide with CEF DOM
// methods.
#undef GetFirstChild
#undef GetNextSibling
#include <cstdint>
#include <d3d11_1.h>
#include <functional>
#include <optional>
#include <string>
#include <vector>
#include <wrl/client.h>

using Microsoft::WRL::ComPtr;
using ReadFrame = std::function<bool(ID3D11Texture2D *)>;
struct FrozenFrame {
  unsigned width, height;
  std::vector<uint8_t> bgra;
};
class Sender : public spoutDX {
  ComPtr<ID3D11Texture2D> reservation;
  void unlock();

public:
  bool with_shared(const ReadFrame &operation);
  bool try_send(ID3D11Texture2D *texture);
};
class Graphics {
public:
#ifdef URL2SPOUT_VERIFY
  unsigned allocations = 0, full_copies = 0;
#endif
  explicit Graphics(const std::string &name);
  ID3D11Device *capture_device() const { return device.Get(); }
  ID3D11Texture2D *browser_frame() const { return frame.Get(); }
  bool with_preview(OutputView view, const ReadFrame &consume);
  std::optional<FrozenFrame> save_frozen();
  bool restore(const FrozenFrame &frozen);
  // Wrap a complete browser paint, including its publication decision.
  void update_browser(bool immediate, const std::function<void()> &paint);
  void capture(ID3D11Texture2D *source);
  void gpu(HANDLE handle, unsigned width, unsigned height);
  void pixels(const void *data, unsigned width, unsigned height);
  ID3D11Texture2D *publish(unsigned width, unsigned height);
  int preview(OutputView view, unsigned width, unsigned height, uint8_t *rgba);
  void stop() { sender.ReleaseSender(); }
  std::string registered_name() { return sender.GetName(); }

private:
  std::string requested_name;
  void use_device(ID3D11Device *selected);
  ComPtr<ID3D11Device> device;
  ComPtr<ID3D11DeviceContext> context;
  ComPtr<ID3D11Texture2D> frame, output, thumbnail, staging;
  ComPtr<ID3D11Query> completed;
  ComPtr<ID3D11VertexShader> vertex;
  ComPtr<ID3D11PixelShader> pixel;
  ComPtr<ID3D11SamplerState> sampler;
  Sender sender;
  // Used only when a browser paint actually diverges from an unscaled stream.
  ComPtr<ID3D11Texture2D> previous;
  bool replacing_published(const std::function<bool()> &operation);
  void preserve_if_unsent(ID3D11Texture2D *old_shared);
  bool has_publication = false;
  // Borrowed only until that particular texture is next written or released.
  ID3D11Texture2D *last_input = nullptr;
  void writing(ID3D11Texture2D *target) {
    if (last_input == target)
      last_input = nullptr;
  }
  int thumbnail_from(ID3D11Texture2D *src, unsigned w, unsigned h,
                     uint8_t *out);
  void copy(ID3D11Texture2D *destination, ID3D11Texture2D *source);
  void texture(ComPtr<ID3D11Texture2D> &target, unsigned w, unsigned h,
               DXGI_FORMAT format, bool readback = false);
  void scale(ID3D11Texture2D *src, ID3D11Texture2D *dst);
};
