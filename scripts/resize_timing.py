def first_visible(matches, clock, moved, timeout):
    """Return elapsed seconds through the first matching screen read."""
    while clock() - moved < timeout:
        if matches():
            return clock() - moved
    return None
