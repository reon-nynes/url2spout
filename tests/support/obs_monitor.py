"""Standalone isolated OBS core/plugin receiver for branch verification. No user OBS profile."""

import ctypes as C, os, pathlib, sys, time

root = pathlib.Path(sys.argv[2]).resolve()
bin = root / "bin/64bit"
os.chdir(bin)
dirs = [os.add_dll_directory(str(bin))]
plugin = next(root.rglob("win-spout.dll"))
dirs.append(os.add_dll_directory(str(plugin.parent)))
lib = C.CDLL(str(bin / "obs.dll"))
p = C.c_void_p
s = C.c_char_p
i = C.c_int
u = C.c_uint32
b = C.c_bool


def fn(name, rt, *args):
    f = getattr(lib, name)
    f.argtypes = args
    f.restype = rt
    return f


def path(v):
    return os.fsencode(v)


class Video(C.Structure):
    _fields_ = (
        [("module", s)]
        + [
            (x, u)
            for x in [
                "fps",
                "den",
                "base_w",
                "base_h",
                "out_w",
                "out_h",
                "fmt",
                "adapter",
            ]
        ]
        + [("gpu", b), ("cs", i), ("range", i), ("scale", i)]
    )


assert fn("obs_startup", b, s, s, p)(
    b"en-US", path(pathlib.Path(sys.argv[3]).parent), None
)
fn("obs_add_data_path", None, s)(path(root / "data/libobs"))
video = Video(b"libobs-d3d11", 30, 1, 1280, 720, 1280, 720, 2, 0, True, 2, 1, 1)
rc = fn("obs_reset_video", i, C.POINTER(Video))(C.byref(video))
assert rc == 0, rc
mod = p()
data = next(
    (x.parent.parent for x in root.rglob("en-US.ini") if "win-spout" in x.as_posix()),
    plugin.parent,
)
rc = fn("obs_open_module", i, C.POINTER(p), s, s)(
    C.byref(mod), path(plugin), path(data)
)
assert rc == 0, rc
assert fn("obs_init_module", b, p)(mod)
settings = fn("obs_data_create", p)()
fn("obs_data_set_string", None, p, s, s)(
    settings, b"spoutsenders", sys.argv[1].encode()
)
src = fn("obs_source_create", p, s, s, p, p)(
    b"spout_capture", b"Persistent test receiver", settings, None
)
assert src
fn("obs_set_output_source", None, u, p)(0, src)
width = fn("obs_source_get_width", u, p)
height = fn("obs_source_get_height", u, p)
stop = pathlib.Path(sys.argv[3])
end = time.monotonic() + 180
old = None
while time.monotonic() < end and not stop.exists():
    wh = (width(src), height(src))
    if wh != old:
        print("SOURCE_SIZE", round(time.monotonic(), 3), *wh, flush=True)
        old = wh
    time.sleep(0.015)
fn("obs_set_output_source", None, u, p)(0, None)
fn("obs_source_release", None, p)(src)
fn("obs_data_release", None, p)(settings)
fn("obs_shutdown", None)()
