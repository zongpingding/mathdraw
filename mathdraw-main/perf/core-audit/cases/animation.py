"""Exercise two cooperating export sessions against a disposable local daemon."""

import json
from pathlib import Path
import socket
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "scripts/text_audit"))
from session import CORE_RPC_VERSION, Session, daemon, panel


def state(reply):
    return reply["error"]["code"] if reply["status"] == "Err" else reply["status"]


def start(owner, path):
    return owner.request("BeginAnim", path=str(path), frame_count=2, fps_num=30, fps_den=1)


def exercise(owner, worker, folder):
    notes = {}
    first = start(owner, folder / "sizes.mdva")["anim_id"]
    later = panel(worker, [], 24., 24.)
    earlier = panel(owner, [], 12., 12.)
    notes["queue_frame_1"] = state(worker.request("PushAnimFrame", anim_id=first, frame_idx=1, diagram=later))
    notes["submit_frame_0"] = state(owner.request("PushAnimFrame", anim_id=first, frame_idx=0, diagram=earlier))
    notes["retry_frame_0"] = state(owner.request("PushAnimFrame", anim_id=first, frame_idx=0, diagram=earlier))
    owner("AbortAnim", anim_id=first)
    second = start(owner, folder / "abort.mdva")["anim_id"]
    notes["worker_abort"] = state(worker.request("AbortAnim", anim_id=second))
    notes["owner_begin"] = state(start(owner, folder / "next.mdva"))
    notes["owner_cleanup"] = state(owner.request("AbortAnim", anim_id=second))
    print(json.dumps(notes, indent=2))


def main():
    binary = ROOT / "target/release/mathdraw-daemon"
    with TemporaryDirectory() as tmp:
        folder = Path(tmp)
        with daemon(binary, CORE_RPC_VERSION, folder / "log") as owner, socket.socket(socket.AF_UNIX) as conn:
            conn.settimeout(10)
            conn.connect(owner.conn.getpeername())
            with conn.makefile("rb") as stream:
                worker = Session(conn, stream, owner.pid)
                worker.version = CORE_RPC_VERSION
                worker("RequireProtocol", version=CORE_RPC_VERSION)
                exercise(owner, worker, folder)
                worker("EndSession")


if __name__ == "__main__":
    main()
