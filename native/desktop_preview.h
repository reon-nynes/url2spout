#pragma once
#include "bridge.h"
#include <algorithm>
#include <array>
#include <cmath>
#include <windows.ui.composition.interop.h>
#include <winrt/Windows.UI.Composition.Desktop.h>

// Runs entirely on the owner of the supplied compositor. No child HWND is
// created, so hit testing remains in the egui window.
class DesktopPreview {
  using Sprite = winrt::Windows::UI::Composition::SpriteVisual;
  winrt::Windows::UI::Composition::Desktop::DesktopWindowTarget target{nullptr};
  std::array<Sprite, 3> bands{nullptr, nullptr, nullptr};

public:
  void
  attach(const winrt::Windows::UI::Composition::Compositor &compositor,
         HWND hwnd,
         const winrt::Windows::UI::Composition::ICompositionSurface &surface) {
    using namespace winrt::Windows::UI::Composition;
    auto interop = compositor.as<
        ABI::Windows::UI::Composition::Desktop::ICompositorDesktopInterop>();
    Desktop::DesktopWindowTarget next{nullptr};
    winrt::check_hresult(interop->CreateDesktopWindowTarget(
        hwnd, TRUE,
        reinterpret_cast<
            ABI::Windows::UI::Composition::Desktop::IDesktopWindowTarget **>(
            winrt::put_abi(next))));
    auto root = compositor.CreateContainerVisual();
    auto brush = compositor.CreateSurfaceBrush(surface);
    brush.Stretch(CompositionStretch::Fill);
    for (auto &sprite : bands) {
      sprite = compositor.CreateSpriteVisual();
      sprite.Brush(brush);
      sprite.Clip(compositor.CreateInsetClip());
      root.Children().InsertAtTop(sprite);
    }
    next.Root(root);
    target = next;
  }
  bool attached() const { return bool(target); }
  void place(PreviewRect panel, PreviewRect clip, float unit) {
    const float w = float(panel.right - panel.left),
                h = float(panel.bottom - panel.top);
    const float edge = unit, handle = 5 * unit;
    // Leave egui's one-point outline and its four nine-point handles exposed.
    // Each sprite clip is antialiased independently. Across a shared fractional
    // edge, two partly covered sprites leave the checkerboard showing through.
    // The panel origin and height are physical integers. Meet at the same pixel
    // boundary, without overlapping and double-blending translucent content.
    const float join = std::round(handle);
    const float rects[][4] = {{handle, edge, w - handle, join},
                              {edge, join, w - edge, h - join},
                              {handle, h - join, w - handle, h - edge}};
    for (size_t i = 0; i < bands.size(); ++i) {
      auto &sprite = bands[i];
      auto &b = rects[i];
      float l = std::max(b[0], float(clip.left - panel.left)),
            t = std::max(b[1], float(clip.top - panel.top)),
            r = std::min(b[2], float(clip.right - panel.left)),
            d = std::min(b[3], float(clip.bottom - panel.top));
      sprite.IsVisible(l < r && t < d);
      if (l >= r || t >= d)
        continue;
      sprite.Size({w, h});
      sprite.Offset({float(panel.left), float(panel.top), 0});
      auto inset =
          sprite.Clip().as<winrt::Windows::UI::Composition::InsetClip>();
      inset.LeftInset(l);
      inset.TopInset(t);
      inset.RightInset(w - r);
      inset.BottomInset(h - d);
    }
  }
  void detach() noexcept {
    // Releasing the target removes its visual tree, including on device loss.
    target = nullptr;
    for (auto &sprite : bands)
      sprite = nullptr;
  }
};
