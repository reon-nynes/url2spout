"""Write an isolated named project and the account-local restart information."""

import json
from pathlib import Path


def write_project(profile, sources, running=(), **preferences):
    project = Path(profile).resolve() / "Studio.url2spout"
    records = [dict(s) for s in sources]
    for index, s in enumerate(records, 1):
        s["key"] = f"fixture-{s.pop('id', index)}"
    project.write_text(
        json.dumps(
            dict(
                version=1,
                sources=records,
                transparent=True,
                defaults=dict(width=1920, height=1080, fps=24, scale=1),
            )
        ),
        encoding="utf8",
    )
    session = dict(
        last_project=str(project),
        preferences=dict(autostart=True, **preferences),
        last_running={str(project): [f"fixture-{i}" for i in running]},
    )
    # Rust canonicalizes Windows workspace keys into the extended-length namespace.
    session["last_running"] = {
        "\\\\?\\" + path: keys for path, keys in session["last_running"].items()
    }
    (project.parent / "workspace-session.json").write_text(
        json.dumps(session), encoding="utf8"
    )
    return project
