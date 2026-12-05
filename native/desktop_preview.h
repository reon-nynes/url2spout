#pragma once
#include "bridge.h"
#include <array>
#include <windows.ui.composition.interop.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.UI.Composition.Desktop.h>

// The surface and corner handles share a local desktop composition tree.
// Neither the outline nor the handles are drawn into the captured texture.
class DesktopPreview {
  using Compositor = winrt::Windows::UI::Composition::Compositor;
  using Container = winrt::Windows::UI::Composition::ContainerVisual;
  using Sprite = winrt::Windows::UI::Composition::SpriteVisual;
  using Shape = winrt::Windows::UI::Composition::ShapeVisual;
  using Rounded =
      winrt::Windows::UI::Composition::CompositionRoundedRectangleGeometry;
  using Brush = winrt::Windows::UI::Composition::CompositionColorBrush;
  winrt::Windows::UI::Composition::Desktop::DesktopWindowTarget target{nullptr};
  Container viewport{nullptr};
  Sprite image{nullptr};
  std::array<Shape, 4> handles{nullptr, nullptr, nullptr, nullptr};
  Rounded outer{nullptr}, inner{nullptr};
  Brush fill{nullptr}, outline{nullptr};

public:
  void
  attach(const Compositor &compositor, HWND hwnd,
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
    viewport = compositor.CreateContainerVisual();
    viewport.Clip(compositor.CreateInsetClip());
    auto brush = compositor.CreateSurfaceBrush(surface);
    brush.Stretch(CompositionStretch::Fill);
    image = compositor.CreateSpriteVisual();
    image.Brush(brush);
    image.Clip(compositor.CreateInsetClip());
    viewport.Children().InsertAtTop(image);

    outer = compositor.CreateRoundedRectangleGeometry();
    inner = compositor.CreateRoundedRectangleGeometry();
    outline = compositor.CreateColorBrush();
    fill = compositor.CreateColorBrush();
    for (auto &handle : handles) {
      handle = compositor.CreateShapeVisual();
      auto border = compositor.CreateSpriteShape(outer);
      border.FillBrush(outline);
      auto face = compositor.CreateSpriteShape(inner);
      face.FillBrush(fill);
      handle.Shapes().Append(border);
      handle.Shapes().Append(face);
      viewport.Children().InsertAtTop(handle);
    }
    next.Root(viewport);
    target = next;
  }
  bool attached() const { return bool(target); }
  void place(const Api::Placement &p) {
    using namespace winrt::Windows::UI::Composition;
    const auto &panel = p.panel, &clip = p.clip;
    const float unit = p.pixels_per_point, side = 9 * unit,
                stroke = 1.5f * unit;
    const float w = float(panel.right - panel.left),
                h = float(panel.bottom - panel.top);
    viewport.Offset({float(clip.left), float(clip.top), 0});
    viewport.Size(
        {float(clip.right - clip.left), float(clip.bottom - clip.top)});
    image.Offset(
        {float(panel.left - clip.left), float(panel.top - clip.top), 0});
    image.Size({w, h});
    // Expose the one-point egui frame. The surface continues unbroken under
    // every rounded handle, including when its center moves outside the view.
    auto inset = image.Clip().as<InsetClip>();
    inset.LeftInset(unit);
    inset.TopInset(unit);
    inset.RightInset(unit);
    inset.BottomInset(unit);

    auto color = [](const uint8_t (&rgba)[4]) -> winrt::Windows::UI::Color {
      return {rgba[3], rgba[0], rgba[1], rgba[2]};
    };
    fill.Color(color(p.handle_colors[0]));
    outline.Color(color(p.handle_colors[1]));
    outer.Size({side, side});
    outer.CornerRadius({2 * unit, 2 * unit});
    inner.Offset({stroke, stroke});
    inner.Size({side - 2 * stroke, side - 2 * stroke});
    inner.CornerRadius({2 * unit - stroke, 2 * unit - stroke});
    for (size_t i = 0; i < handles.size(); ++i) {
      int x = (i & 1) ? panel.right : panel.left;
      int y = (i & 2) ? panel.bottom : panel.top;
      auto &handle = handles[i];
      handle.IsVisible(x >= clip.left && x <= clip.right && y >= clip.top &&
                       y <= clip.bottom);
      handle.Size({side, side});
      handle.Offset(
          {float(x - clip.left) - side / 2, float(y - clip.top) - side / 2, 0});
    }
  }
  void detach() noexcept {
    target = nullptr;
    viewport = nullptr;
    image = nullptr;
    for (auto &handle : handles)
      handle = nullptr;
    outer = inner = nullptr;
    fill = outline = nullptr;
  }
};
