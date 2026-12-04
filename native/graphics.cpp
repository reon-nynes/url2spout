#include "graphics.h"
#include <algorithm>
#include <cstdio>
#include <d3dcompiler.h>
#include <stdexcept>
#include <thread>

static void check(HRESULT result, const char *operation) {
  if (FAILED(result)) {
    char message[160];
    snprintf(message, sizeof(message), "%s (HRESULT 0x%08lx)", operation,
             result);
    throw std::runtime_error(message);
  }
}
Graphics::Graphics(const std::string &name) : requested_name(name) {
  use_device(nullptr);
}
void Graphics::use_device(ID3D11Device *selected) {
  sender.CloseDirectX11();
  context.Reset();
  device.Reset();
  completed.Reset();
  frame.Reset();
  output.Reset();
  last_input = nullptr;
  has_publication = false;
  thumbnail.Reset();
  staging.Reset();
  vertex.Reset();
  pixel.Reset();
  sampler.Reset();
  if (selected) {
    device = selected;
    device->GetImmediateContext(&context);
  } else
    check(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr,
                            D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0,
                            D3D11_SDK_VERSION, &device, nullptr, &context),
          "Create D3D11 device");
  if (!sender.OpenDirectX11(device.Get()) ||
      !sender.SetSenderName(requested_name.c_str()))
    throw std::runtime_error("Unable to initialize Spout sender");
  sender.SetSenderFormat(DXGI_FORMAT_B8G8R8A8_UNORM);
}
void Graphics::copy(ID3D11Texture2D *dst, ID3D11Texture2D *src) {
#ifdef URL2SPOUT_VERIFY
  ++full_copies;
#endif
  context->CopyResource(dst, src);
}
void Graphics::texture(ComPtr<ID3D11Texture2D> &target, unsigned w, unsigned h,
                       DXGI_FORMAT format, bool readback) {
  D3D11_TEXTURE2D_DESC desc{};
  if (target) {
    target->GetDesc(&desc);
    if (desc.Width == w && desc.Height == h && desc.Format == format)
      return;
  }
  desc = {};
  desc.Width = w;
  desc.Height = h;
  desc.Format = format;
  desc.MipLevels = desc.ArraySize = desc.SampleDesc.Count = 1;
  desc.Usage = readback ? D3D11_USAGE_STAGING : D3D11_USAGE_DEFAULT;
  desc.BindFlags =
      readback ? 0 : D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET;
  desc.CPUAccessFlags = readback ? D3D11_CPU_ACCESS_READ : 0;
  ComPtr<ID3D11Texture2D> next;
  check(device->CreateTexture2D(&desc, nullptr, &next),
        "Allocate frame texture");
#ifdef URL2SPOUT_VERIFY
  ++allocations;
#endif
  target = std::move(next);
}
void Graphics::gpu(HANDLE handle, unsigned width, unsigned height) {
  ComPtr<ID3D11Device1> device1;
  check(device.As(&device1), "Query D3D11.1");
  ComPtr<ID3D11Texture2D> source;
  HRESULT opened = device1->OpenSharedResource1(handle, IID_PPV_ARGS(&source));
  // Hybrid laptops can place Chromium on a different physical adapter.
  if (FAILED(opened) && !frame) {
    ComPtr<IDXGIFactory1> factory;
    check(CreateDXGIFactory1(IID_PPV_ARGS(&factory)),
          "Enumerate display adapters");
    for (UINT i = 0;; ++i) {
      ComPtr<IDXGIAdapter1> adapter;
      if (factory->EnumAdapters1(i, &adapter) != S_OK)
        break;
      ComPtr<ID3D11Device> candidate;
      if (FAILED(D3D11CreateDevice(adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN,
                                   nullptr, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                                   nullptr, 0, D3D11_SDK_VERSION, &candidate,
                                   nullptr, nullptr)))
        continue;
      ComPtr<ID3D11Device1> other;
      if (FAILED(candidate.As(&other)))
        continue;
      opened = other->OpenSharedResource1(handle, IID_PPV_ARGS(&source));
      if (SUCCEEDED(opened)) {
        use_device(candidate.Get());
        break;
      }
    }
  }
  check(opened, "Open Chromium texture on available D3D11 adapters");
  if (!completed) {
    D3D11_QUERY_DESC query{D3D11_QUERY_EVENT, 0};
    check(device->CreateQuery(&query, &completed), "Create copy fence");
  }
  D3D11_TEXTURE2D_DESC desc{};
  source->GetDesc(&desc);
  width = width ? std::min(width, desc.Width) : desc.Width;
  height = height ? std::min(height, desc.Height) : desc.Height;
  writing(frame.Get());
  texture(frame, width, height, desc.Format);
  D3D11_BOX area{0, 0, 0, width, height, 1};
  context->CopySubresourceRegion(frame.Get(), 0, 0, 0, 0, source.Get(), 0,
                                 &area);
  context->End(completed.Get());
  context->Flush();
  HRESULT result;
  while ((result = context->GetData(completed.Get(), nullptr, 0,
                                    D3D11_ASYNC_GETDATA_DONOTFLUSH)) == S_FALSE)
    std::this_thread::yield();
  check(result, "Complete Chromium texture copy");
}
void Graphics::pixels(const void *data, unsigned w, unsigned h) {
  writing(frame.Get());
  texture(frame, w, h, DXGI_FORMAT_B8G8R8A8_UNORM);
  context->UpdateSubresource(frame.Get(), 0, nullptr, data, w * 4, 0);
}
// The Windows capture frame pool uses this Graphics instance's D3D11 device.
void Graphics::capture(ID3D11Texture2D *source) {
  D3D11_TEXTURE2D_DESC desc{};
  source->GetDesc(&desc);
  writing(frame.Get());
  texture(frame, desc.Width, desc.Height, desc.Format);
  copy(frame.Get(), source);
}
void Graphics::scale(ID3D11Texture2D *src, ID3D11Texture2D *dst) {
  if (!vertex) {
    static const char shader[] = R"(
        struct V { float4 pos:SV_POSITION; float2 uv:TEXCOORD0; };
        V vs(uint idx:SV_VertexID) {
          V v; v.uv=float2((idx<<1)&2,idx&2);
          v.pos=float4(v.uv*float2(2,-2)+float2(-1,1),0,1); return v;
        }
        Texture2D page:register(t0); SamplerState linearSampler:register(s0);
        float4 ps(V v):SV_TARGET { return page.Sample(linearSampler,v.uv); })";
    ComPtr<ID3DBlob> vs, ps;
    check(D3DCompile(shader, sizeof(shader) - 1, nullptr, nullptr, nullptr,
                     "vs", "vs_4_0", 0, 0, &vs, nullptr),
          "Compile resize vertex shader");
    check(D3DCompile(shader, sizeof(shader) - 1, nullptr, nullptr, nullptr,
                     "ps", "ps_4_0", 0, 0, &ps, nullptr),
          "Compile resize pixel shader");
    check(device->CreateVertexShader(vs->GetBufferPointer(),
                                     vs->GetBufferSize(), nullptr, &vertex),
          "Create vertex shader");
    check(device->CreatePixelShader(ps->GetBufferPointer(), ps->GetBufferSize(),
                                    nullptr, &pixel),
          "Create pixel shader");
    D3D11_SAMPLER_DESC d{};
    d.Filter = D3D11_FILTER_MIN_MAG_MIP_LINEAR;
    d.AddressU = d.AddressV = d.AddressW = D3D11_TEXTURE_ADDRESS_CLAMP;
    d.ComparisonFunc = D3D11_COMPARISON_NEVER;
    d.MaxLOD = D3D11_FLOAT32_MAX;
    check(device->CreateSamplerState(&d, &sampler), "Create resize sampler");
  }
  ComPtr<ID3D11ShaderResourceView> srv;
  ComPtr<ID3D11RenderTargetView> rtv;
  check(device->CreateShaderResourceView(src, nullptr, &srv),
        "Create frame view");
  check(device->CreateRenderTargetView(dst, nullptr, &rtv),
        "Create output view");
  D3D11_TEXTURE2D_DESC desc{};
  dst->GetDesc(&desc);
  D3D11_VIEWPORT vp{0, 0, float(desc.Width), float(desc.Height), 0, 1};
  context->RSSetViewports(1, &vp);
  context->OMSetRenderTargets(1, rtv.GetAddressOf(), nullptr);
  context->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
  context->VSSetShader(vertex.Get(), nullptr, 0);
  context->PSSetShader(pixel.Get(), nullptr, 0);
  context->PSSetShaderResources(0, 1, srv.GetAddressOf());
  context->PSSetSamplers(0, 1, sampler.GetAddressOf());
  context->Draw(3, 0);
  ID3D11ShaderResourceView *empty = nullptr;
  context->PSSetShaderResources(0, 1, &empty);
  context->OMSetRenderTargets(0, nullptr, nullptr);
}
// SpoutDX::SendTexture also returns true when the receiver owns the texture.
bool Sender::try_send(ID3D11Texture2D *image) {
  D3D11_TEXTURE2D_DESC desc{};
  image->GetDesc(&desc);
  // CheckSender replaces and advertises the shared texture on size changes.
  // Hold the existing texture mutex until the replacement contains valid
  // pixels.
  ComPtr<ID3D11Texture2D> locked = m_pSharedTexture;
  if (locked && !frame.CheckTextureAccess(locked.Get()))
    return false;
  if (!CheckSender(desc.Width, desc.Height, desc.Format)) {
    if (locked)
      frame.AllowTextureAccess(locked.Get());
    throw std::runtime_error("Spout could not register or resize the sender");
  }
  if (!locked && !frame.CheckTextureAccess(m_pSharedTexture))
    return false;
  m_pImmediateContext->CopyResource(m_pSharedTexture, image);
  m_pImmediateContext->Flush();
  frame.SetNewFrame();
  frame.AllowTextureAccess(locked ? locked.Get() : m_pSharedTexture);
  check(m_pd3dDevice->GetDeviceRemovedReason(), "Publish on sender adapter");
  return true;
}
bool Sender::read(const ReadFrame &consume) {
  auto *shared = m_pSharedTexture;
  if (!shared || !frame.CheckTextureAccess(shared))
    return false;
  struct Unlock {
    Sender &sender;
    ID3D11Texture2D *shared;
    ~Unlock() {
      sender.m_pImmediateContext->Flush();
      sender.frame.AllowTextureAccess(shared);
    }
  } unlock{*this, shared};
  return consume(shared);
}
bool Graphics::with_preview(OutputView view, const ReadFrame &consume) {
  if (view == OutputView::Browser)
    return consume(frame.Get());
  if (!has_publication || last_input)
    return consume(last_input);
  return sender.read(consume);
}
ID3D11Texture2D *Graphics::publish(unsigned w, unsigned h) {
  if (!frame)
    return nullptr;
  D3D11_TEXTURE2D_DESC desc{};
  frame->GetDesc(&desc);
  auto *result = frame.Get();
  if (desc.Width != w || desc.Height != h ||
      desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM) {
    writing(output.Get());
    texture(output, w, h, DXGI_FORMAT_B8G8R8A8_UNORM);
    scale(frame.Get(), output.Get());
    result = output.Get();
  }
  if (!sender.try_send(result))
    return nullptr;
  has_publication = true;
  return last_input = result;
}
std::optional<FrozenFrame> Graphics::save_frozen() {
  std::optional<FrozenFrame> saved;
  with_preview(OutputView::Stream, [&](ID3D11Texture2D *image) {
    if (!image)
      return false;
    D3D11_TEXTURE2D_DESC desc{};
    image->GetDesc(&desc);
    FrozenFrame next{
        desc.Width, desc.Height,
        std::vector<uint8_t>(size_t(desc.Width) * desc.Height * 4)};
    ComPtr<ID3D11Texture2D> readback;
    texture(readback, desc.Width, desc.Height, desc.Format, true);
    copy(readback.Get(), image);
    D3D11_MAPPED_SUBRESOURCE mapped{};
    check(context->Map(readback.Get(), 0, D3D11_MAP_READ, 0, &mapped),
          "Read frozen publication");
    for (unsigned y = 0; y < desc.Height; ++y)
      memcpy(next.bgra.data() + size_t(y) * desc.Width * 4,
             static_cast<const uint8_t *>(mapped.pData) +
                 size_t(y) * mapped.RowPitch,
             desc.Width * 4);
    context->Unmap(readback.Get(), 0);
    saved = std::move(next);
    return true;
  });
  return saved;
}
bool Graphics::restore(const FrozenFrame &frozen) {
  texture(output, frozen.width, frozen.height, DXGI_FORMAT_B8G8R8A8_UNORM);
  context->UpdateSubresource(output.Get(), 0, nullptr, frozen.bgra.data(),
                             frozen.width * 4, 0);
  if (!sender.try_send(output.Get()))
    return false;
  last_input = output.Get();
  has_publication = true;
  return true;
}
int Graphics::preview(OutputView view, unsigned w, unsigned h, uint8_t *rgba) {
  if (!w || !h || w > 1024 || h > 1024)
    return 0;
  return with_preview(view, [&](auto *source) {
    return source && thumbnail_from(source, w, h, rgba);
  });
}
int Graphics::thumbnail_from(ID3D11Texture2D *source, unsigned w, unsigned h,
                             uint8_t *rgba) {
  texture(thumbnail, w, h, DXGI_FORMAT_B8G8R8A8_UNORM);
  scale(source, thumbnail.Get());
  texture(staging, w, h, DXGI_FORMAT_B8G8R8A8_UNORM, true);
  copy(staging.Get(), thumbnail.Get());
  D3D11_MAPPED_SUBRESOURCE map{};
  check(context->Map(staging.Get(), 0, D3D11_MAP_READ, 0, &map),
        "Read preview");
  for (unsigned y = 0; y < h; ++y) {
    auto *row = static_cast<const uint8_t *>(map.pData) + y * map.RowPitch;
    for (unsigned x = 0; x < w; ++x, row += 4, rgba += 4) {
      rgba[0] = row[2];
      rgba[1] = row[1];
      rgba[2] = row[0];
      rgba[3] = row[3];
    }
  }
  context->Unmap(staging.Get(), 0);
  return 1;
}
