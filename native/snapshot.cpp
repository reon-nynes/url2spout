#include "snapshot.h"
#include <winrt/base.h>
#include <wrl/client.h>

void decode_snapshot(IWICImagingFactory *factory, IStream *stream,
                     unsigned width, unsigned height,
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
}
