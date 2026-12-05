"""Runs physical live-resize validation with an additional fixed-name OBS capture plugin observer."""

import os, pathlib, re, subprocess, sys, tempfile

repo = pathlib.Path(__file__).resolve().parent.parent
ev = os.environ.copy()
engine = sys.argv[1].lower()
ev["URL2SPOUT_TEST_APP"] = str((repo / sys.argv[2] / "url2spout.exe").resolve())
ev["URL2SPOUT_FRAME_MODE"] = "GpuOverlay"
ev["URL2SPOUT_TEST_PAGE_SCALE"] = "1"
obsdir = pathlib.Path(sys.argv[3]).resolve()
assert (obsdir / "bin/64bit/obs.dll").is_file()
assert any(obsdir.rglob("win-spout.dll"))
log = repo / f"target/obs-{engine}-plugin.log"
with (
    tempfile.TemporaryDirectory(prefix="url2spout-obs-") as temp,
    log.open("wb") as out,
):
    stop = pathlib.Path(temp) / "stop"
    ui = subprocess.Popen(
        [sys.executable, str(repo / "scripts/test_live_resize.py"), engine], env=ev
    )
    obs = subprocess.Popen(
        [
            sys.executable,
            str(repo / "tests/support/obs_monitor.py"),
            f"ResizeQA-{engine}-{ui.pid}",
            str(obsdir),
            str(stop),
        ],
        stdout=out,
        stderr=subprocess.STDOUT,
    )
    try:
        assert ui.wait(timeout=160) == 0, "visible UI/receiver test failed"
    finally:
        stop.touch()
        try:
            status = obs.wait(15)
        except subprocess.TimeoutExpired:
            obs.terminate()
            obs.wait(10)
            raise
    assert status == 0, f"OBS observer failed ({status}), see {log}"
data = log.read_text(errors="replace")
dims = [
    (int(w), int(h)) for w, h in re.findall(r"SOURCE_SIZE [0-9.]+ (\d+) (\d+)", data)
]
while dims and dims[0] == (100, 100):
    dims.pop(0)
while dims and dims[-1] == (100, 100):
    dims.pop()
print("OBS dimensions:", dims, flush=True)
assert (
    len(dims) == 5
    and dims[0] == dims[2] == dims[4] == (1000, 600)
    and dims[1] == dims[3]
    and dims[0] != dims[1]
), dims
print("PASS one pinned OBS 33.0.3 spout_capture source, no manual reselect", flush=True)
