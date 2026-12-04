def first_visible(matches, clock, moved, timeout):
    """Return elapsed seconds through the first matching screen read."""
    while clock() - moved < timeout:
        if matches():
            return clock() - moved
    return None


def capture_path(metrics_row, requested):
    actual = {"1": "GpuOverlay", "2": "PixelOverlay"}.get(metrics_row.split()[3])
    expected = "PixelOverlay" if requested == "Fallback" else requested
    assert actual == expected, (requested, actual, metrics_row)
    return actual
