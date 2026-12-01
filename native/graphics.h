#pragma once
#include "SpoutDX.h"
#include <cstdint>
#include <d3d11_1.h>
#include <string>
#include <vector>
#include <wrl/client.h>

using Microsoft::WRL::ComPtr;
class Sender : public spoutDX {
public:
  bool try_send(ID3D11Texture2D *texture);
  ID3D11Texture2D *published_texture() const { return m_pSharedTexture; }
};
class Graphics {
public:
  explicit Graphics(const std::string &name);
  ID3D11Device *capture_device() const { return device.Get(); }
  void capture(ID3D11Texture2D *source);
  void pixels(const void *data, unsigned width, unsigned height);
  bool publish(unsigned width, unsigned height);
  int preview(unsigned width, unsigned height, uint8_t *rgba);
  std::string registered_name() { return sender.GetName(); }

private:
  ComPtr<ID3D11Device> device;
  ComPtr<ID3D11DeviceContext> context;
  ComPtr<ID3D11Texture2D> frame, output, thumbnail, staging;
  ComPtr<ID3D11VertexShader> vertex;
  ComPtr<ID3D11PixelShader> pixel;
  ComPtr<ID3D11SamplerState> sampler;
  Sender sender;
  void texture(ComPtr<ID3D11Texture2D> &target, unsigned w, unsigned h,
               DXGI_FORMAT format, bool readback = false);
  void scale(ID3D11Texture2D *src, ID3D11Texture2D *dst);
};
