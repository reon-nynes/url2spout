#include "texture_preview.h"
#include "desktop_preview.h"
#include <DispatcherQueue.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <windows.h>
#include <winrt/Windows.System.h>

using namespace winrt;
using namespace Windows::UI::Composition;
struct PreviewSurface::State {
  intptr_t hwnd;
  Api::Placement placement;
  Windows::System::DispatcherQueueController queue{nullptr};
  Compositor compositor{nullptr};
  DesktopPreview display;
  com_ptr<ID3D11Device> device;
  com_ptr<IDXGISwapChain1> chain;
  DXGI_SWAP_CHAIN_DESC1 desc{};
  State(intptr_t window, Api::Placement p) : hwnd(window), placement(p) {
    if (!Windows::System::DispatcherQueue::GetForCurrentThread()) {
      DispatcherQueueOptions options{sizeof(options), DQTYPE_THREAD_CURRENT,
                                     DQTAT_COM_NONE};
      check_hresult(CreateDispatcherQueueController(
          options,
          reinterpret_cast<ABI::Windows::System::IDispatcherQueueController **>(
              put_abi(queue))));
    }
    compositor = Compositor();
  }
  void bind(ID3D11Device *next, UINT width, UINT height, DXGI_FORMAT format) {
    display.detach();
    chain = nullptr;
    device.copy_from(next);
    auto dxgi = device.as<IDXGIDevice>();
    com_ptr<IDXGIAdapter> adapter;
    check_hresult(dxgi->GetAdapter(adapter.put()));
    com_ptr<IDXGIFactory2> factory;
    check_hresult(adapter->GetParent(IID_PPV_ARGS(factory.put())));
    desc = {};
    desc.Width = width;
    desc.Height = height;
    desc.Format = format;
    desc.SampleDesc.Count = 1;
    desc.BufferCount = 2;
    desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
    desc.Scaling = DXGI_SCALING_STRETCH;
    desc.AlphaMode = DXGI_ALPHA_MODE_PREMULTIPLIED;
    check_hresult(factory->CreateSwapChainForComposition(next, &desc, nullptr,
                                                         chain.put()));
    ICompositionSurface surface{nullptr};
    check_hresult(
        compositor.as<ABI::Windows::UI::Composition::ICompositorInterop>()
            ->CreateCompositionSurfaceForSwapChain(
                chain.get(),
                reinterpret_cast<
                    ABI::Windows::UI::Composition::ICompositionSurface **>(
                    put_abi(surface))));
    display.attach(compositor, reinterpret_cast<HWND>(hwnd), surface);
    display.place(placement.panel, placement.clip, placement.pixels_per_point);
  }
  void draw(ID3D11Texture2D *frame) {
    D3D11_TEXTURE2D_DESC src{};
    frame->GetDesc(&src);
    com_ptr<ID3D11Device> owner;
    frame->GetDevice(owner.put());
    if (!chain || !display.attached() || owner.get() != device.get() ||
        desc.Format != src.Format)
      bind(owner.get(), src.Width, src.Height, src.Format);
    else if (desc.Width != src.Width || desc.Height != src.Height) {
      check_hresult(
          chain->ResizeBuffers(0, src.Width, src.Height, src.Format, 0));
      desc.Width = src.Width;
      desc.Height = src.Height;
    }
    com_ptr<ID3D11Texture2D> back;
    check_hresult(chain->GetBuffer(0, IID_PPV_ARGS(back.put())));
    com_ptr<ID3D11DeviceContext> ctx;
    owner->GetImmediateContext(ctx.put());
    ctx->CopyResource(back.get(), frame);
    check_hresult(chain->Present(0, 0));
  }
};
PreviewSurface::PreviewSurface() = default;
PreviewSurface::~PreviewSurface() = default;
bool PreviewSurface::attach(intptr_t hwnd, Api::Placement p,
                            ID3D11Device *device,
                            ID3D11Texture2D *frame) noexcept {
  try {
    detach();
    state = std::make_unique<State>(hwnd, p);
    if (frame)
      state->draw(frame);
    else
      state->bind(device, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM);
    return true;
  } catch (...) {
    detach();
    return false;
  }
}
void PreviewSurface::present(ID3D11Texture2D *frame) noexcept {
  if (state) {
    if (!frame) {
      // A view change can precede the first successful stream publication.
      state->display.detach();
      return;
    }
    try {
      state->draw(frame);
    } catch (...) {
      // Retain the requested placement. A replacement device/frame can arrive
      // without another egui placement change.
      state->display.detach();
      state->chain = nullptr;
      state->device = nullptr;
    }
  }
}
void PreviewSurface::place(Api::Placement p) noexcept {
  if (state) {
    state->placement = p;
    if (!state->display.attached())
      return;
    try {
      state->display.place(p.panel, p.clip, p.pixels_per_point);
    } catch (...) {
      state->display.detach();
    }
  }
}
void PreviewSurface::detach() noexcept { state.reset(); }
