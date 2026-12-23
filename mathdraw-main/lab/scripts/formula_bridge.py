"""Trusted local bridge. A cache entry is valid only in its own live session."""
from contextlib import ExitStack, suppress
import json
import subprocess
import sys
import time

from formula.live import OUT, Inexact, process, setup
from formula.convert import packet, Fallback
from formula.fallback import full_page


def render(template, formula, session, reply):
    begin = time.monotonic_ns()
    reason = None
    try:
        if reply and reply["routed"]=="fast":
            with suppress(Inexact):
                session.preview(reply)
        dl = session.converge(request=bool(reply))
        ready = time.monotonic_ns()
        result = packet(dl)
    except (Fallback,Inexact) as exc:
        ready = time.monotonic_ns()
        reason = str(exc)
        result = full_page(template,formula,reason)
    return result,reason,(ready-begin)/1000,(time.monotonic_ns()-ready)/1000


def serve():
    template = setup()
    session = None
    starts = 0
    with ExitStack() as stack, (OUT/"bridge.jsonl").open("w") as log:
        for line in sys.stdin:
            begin = time.monotonic_ns()
            formula = line.rstrip("\n")
            try:
                source = template.replace("@FORMULA@",formula).encode()
                if not session or session.child.poll() is not None:
                    stack.close()
                    starts += 1
                    session = stack.enter_context(process(source,"live-"+str(starts)))
                    reply = None
                else:
                    reply = session.edit(source)
                route = reply["routed"] if reply else "cold"
                protocol = (time.monotonic_ns()-begin)/1000
                layout = conversion = 0
                if route!="cache":
                    result,reason,layout,conversion = render(template,formula,session,reply)
                page = result.split('"')[1] if reason else None
                record = dict(page=page,revision=session.revision,route=route,starts=starts,exact=True,
                              fallback=reason,input=formula,layout_us=layout,convert_us=conversion,protocol_us=protocol)
            except (OSError,ValueError,RuntimeError,KeyError,IndexError,subprocess.SubprocessError) as exc:
                stack.close()
                session = None
                record = dict(input=formula,error=str(exc),starts=starts,exact=False)
                result = "Failure "+json.dumps(str(exc),ensure_ascii=False)
            print(json.dumps(record),file=log,flush=True)
            print(result,flush=True)


if __name__=="__main__":
    serve()
