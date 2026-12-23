#!/usr/bin/env python3
"""Measure Core RPC SSI near tangency between two unit spheres."""
import argparse
import json
import math
import socket
import struct
import subprocess
from pathlib import Path

import msgpack


def exchange(sock, stream, **req):
    data = msgpack.packb(req, use_bin_type=True)
    sock.sendall(struct.pack(">I", len(data)) + data)
    raw = stream.read(4)
    if len(raw) != 4:
        raise RuntimeError("short Core response header")
    size, = struct.unpack(">I", raw)
    return msgpack.unpackb(stream.read(size), raw=False)


def measure(distance, res, span, syms, result):
    bs = result.get("branches", [])
    ps = [p for branch in bs for p in branch]
    h = distance / 2
    radius = math.sqrt(max(0.0, 1-h*h))
    angles = sorted(math.atan2(y,x) for x,y,z in ps)
    gap = max((b-a for a,b in zip(angles, angles[1:]+[angles[0]+2*math.pi])), default=None) if angles else None
    residual = max((max(abs(x*x+y*y+(z+h)**2-1),abs(x*x+y*y+(z-h)**2-1))
                    for x,y,z in ps), default=None)
    arc = sum(math.dist(a,b) for br in bs for a,b in zip(br,br[1:]))
    def angular_steps(branch):
        theta = [math.atan2(y,x) for x,y,_ in branch]
        return [math.remainder(b-a,2*math.pi) for a,b in zip(theta,theta[1:])]
    turns = [angular_steps(br) for br in bs]
    return dict(d=distance, res=res, bbox=span, require_symbolic=syms,
                status=result.get("status"), error=result.get("error"),
                backend=result.get("backend"), fallback=result.get("fallback_reason"),
                completeness=result.get("completeness"),
                branches=len(bs), points=len(ps), singularities=result.get("singularities"),
                radius=radius, max_residual=residual,
                max_radius_error=max((abs(math.hypot(x,y)-radius) for x,y,z in ps),default=None),
                max_gap_deg=None if gap is None else math.degrees(gap),
                endpoint_gaps=[math.dist(b[0],b[-1]) for b in bs if len(b)>1],
                winding=[sum(q)/(2*math.pi) for q in turns],
                absolute_turns=[sum(map(abs,q))/(2*math.pi) for q in turns],
                length_ratio=arc / (2*math.pi*radius) if radius else None,
                raw_branches=bs)


def probe(parent, args):
    parent.settimeout(30)
    with parent.makefile("rb") as stream:
        assert exchange(parent, stream, op="RequireProtocol", version=10)["status"] == "Ok"
        ds = [1.8, 1.99, 1.9999, 1.999999, 2.0, 2.000001, 2.0001, 2.01]
        samples = [(d,24,1.2) for d in ds]
        samples += [(d,96,1.2) for d in (1.9999,1.999999,2.0,2.000001)]
        samples += [(d,24,s) for d,s in ((1.9999,0.03),(1.999999,0.003),(2.0,0.003),(2.000001,0.003))]
        if args.default:
            samples = [(d,24,2.5) for d in ds]
        for distance,res,span in samples:
            h = distance/2
            r = exchange(parent,stream,op="IntersectSurfaces",
                         eq1=f"x^2+y^2+(z+{h:.15g})^2-1",
                         eq2=f"x^2+y^2+(z-{h:.15g})^2-1",
                         grid_res=res,bbox_min=[-span]*3,bbox_max=[span]*3,
                         max_newton_iters=12 if args.default else 14,
                         tol=1e-10 if args.default else 1e-8,
                         max_trace_steps=4000 if args.default else 8000,
                         timeout_ms=None if args.default else 9000,require_symbolic=args.symbolic)
            print(json.dumps(measure(distance,res,span,args.symbolic,r),ensure_ascii=False),flush=True)
        exchange(parent,stream,op="EndSession")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("backend",type=Path,nargs="?")
    p.add_argument("worker",type=Path,nargs="?")
    p.add_argument("--socket",type=Path,help="Connect to a running standard mathdraw-daemon")
    p.add_argument("--symbolic",action="store_true")
    p.add_argument("--default",action="store_true",help="Use Plain's default SSI bbox, resolution, tolerance and iteration limits")
    args = p.parse_args()
    if args.socket:
        if args.backend or args.worker:
            p.error("choose --socket or the socketpair backend/worker, not both")
        with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as parent:
            parent.settimeout(30)
            parent.connect(str(args.socket))
            probe(parent,args)
    else:
        if not args.backend or not args.worker:
            p.error("backend and worker are required without --socket")
        parent, child = socket.socketpair()
        with parent, child:
            with subprocess.Popen([args.backend.resolve(),str(child.fileno()),args.worker.resolve()],
                                  pass_fds=(child.fileno(),)) as process:
                child.close()
                probe(parent,args)
                parent.shutdown(socket.SHUT_WR)
                assert process.wait(timeout=8)==0


if __name__=="__main__":
    main()
