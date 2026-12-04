#include "snapshot.h"
#include <algorithm>
#include <cmath>
#include <winrt/base.h>
#include <wrl/client.h>

bool decode_snapshot(IWICImagingFactory *factory, IStream *stream,
                     unsigned width, unsigned height, double page_scale,
                     unsigned monitor_dpi, SnapshotScale &capture_scale,
                     std::vector<uint8_t> &pixels) {
  using Microsoft::WRL::ComPtr;
  LARGE_INTEGER zero{};
  winrt::check_hresult(stream->Seek(zero, STREAM_SEEK_SET, nullptr));
  ComPtr<IWICBitmapDecoder> decoder;
  winrt::check_hresult(factory->CreateDecoderFromStream(
      stream, nullptr, WICDecodeMetadataCacheOnDemand, &decoder));
  ComPtr<IWICBitmapFrameDecode> frame;
  winrt::check_hresult(decoder->GetFrame(0, &frame));
  UINT w = 0, h = 0;
  winrt::check_hresult(frame->GetSize(&w, &h));
  // The controller uses raw-pixel bounds. Chromium can round to a logical
  // viewport first (721x1279 at 1.5 DPR becomes a 722x1280 PNG).
  // Some runtimes also apply the monitor's DPI scale to captures. Detect
  // that convention once per page: accepting either on each resize could
  // mistake the previous, larger layout for a DPI-scaled settled frame.
  auto matches = [&](unsigned target, unsigned actual, double factor) {
    double logical = std::max(1.0, std::round(target / page_scale));
    auto rounded = [actual](double value) {
      return actual == std::floor(value) || actual == std::ceil(value);
    };
    // A fractional CSS viewport may be rounded outward before rasterizing
    // (649 raw pixels at 1.25 DPR can yield 520 CSS pixels, then 650 PNG pixels).
    const double outward = std::ceil(target / page_scale);
    return rounded(target * factor) || rounded(logical * page_scale * factor) ||
           actual == std::ceil(outward * page_scale * factor);
  };
  auto eligible = [&](double factor) {
    return matches(width, w, factor) && matches(height, h, factor);
  };
  if (capture_scale != SnapshotScale::monitor && eligible(1.0)) {
    if (monitor_dpi != 96)
      capture_scale = SnapshotScale::raw;
  } else if (capture_scale != SnapshotScale::raw && monitor_dpi &&
             eligible(monitor_dpi / 96.0)) {
    if (monitor_dpi != 96)
      capture_scale = SnapshotScale::monitor;
  } else {
    return false;
  }
  ComPtr<IWICBitmapSource> source = frame;
  if (w != width || h != height) {
    // Preview dimensions can include the monitor's DPI scale.
    ComPtr<IWICBitmapScaler> scaler;
    winrt::check_hresult(factory->CreateBitmapScaler(&scaler));
    winrt::check_hresult(scaler->Initialize(frame.Get(), width, height,
                                            WICBitmapInterpolationModeLinear));
    source = scaler;
  }
  ComPtr<IWICFormatConverter> converter;
  winrt::check_hresult(factory->CreateFormatConverter(&converter));
  winrt::check_hresult(converter->Initialize(
      source.Get(), GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone,
      nullptr, 0, WICBitmapPaletteTypeCustom));
  pixels.resize(size_t(width) * height * 4);
  winrt::check_hresult(converter->CopyPixels(
      nullptr, width * 4, static_cast<UINT>(pixels.size()), pixels.data()));
  return true;
}
