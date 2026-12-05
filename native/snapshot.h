#pragma once
#include <cstdint>
#include <objidl.h>
#include <vector>
#include <wincodec.h>
enum class SnapshotScale { unknown, raw, monitor };
// CapturePreview writes a PNG. Spout and egui consume premultiplied BGRA.
bool decode_snapshot(IWICImagingFactory *factory, IStream *stream,
                     unsigned width, unsigned height, double page_scale,
                     unsigned monitor_dpi, SnapshotScale &capture_scale,
                     std::vector<uint8_t> &pixels);
