#pragma once
#include <cstdint>
#include <objidl.h>
#include <vector>
#include <wincodec.h>
// CapturePreview writes a PNG. Spout and egui consume premultiplied BGRA.
void decode_snapshot(IWICImagingFactory *factory, IStream *stream,
                     unsigned width, unsigned height,
                     std::vector<uint8_t> &pixels);
