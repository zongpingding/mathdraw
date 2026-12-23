"""Event reducer, protocol and drawing edge cases."""
from copy import deepcopy
import queue

from .convert import Fallback, convert, transform, update_stack
from .live import FORMULA, Session, process, setup


def exercise(dl):
    for item in (["LITERAL"],["image"],["matrix"],["unsupported"]):
        copy = deepcopy(dl)
        copy["lines"][0]["items"].insert(2,item)
        try:
            convert(copy)
        except Fallback:
            continue
        raise AssertionError(item)
    state = {}
    assert update_stack(state,["c",0,0,"0.2 g"])==[.2]*3
    assert update_stack(state,["c",0,1,"1 0 0 rg 1 0 0 RG"])==[1.,0.,0.]
    assert update_stack(state,["c",1,1,"0 g"])==[0.]*3
    assert update_stack(state,["c",0,2])==[.2]*3
    assert transform(dict(extend=1200,slant=180),10000)==(1.212,0.,.18,1.)
    events = queue.Queue()
    session = Session(None,events,b"")
    events.put(dict(event="LayoutUpdate",versions=dict(source_revision=0)))
    events.put(dict(event="ParagraphUpdate",status="removed",par_id=2))
    session.paragraphs[2]=dl
    session.wait(lambda e:e["event"]=="ParagraphUpdate")
    assert not session.paragraphs and session.final is None
    session.pages = {1:dict(exact=True,dl=dl),2:dict(exact=True)}
    session.layout(dict(compile=dict(state="Ok"),convergence=dict(state="Converged"),pages_total=1,pages_changed=[]))
    assert session.final==dl and list(session.pages)==[1]
    try:
        session.wait(lambda e:False,.001)
    except TimeoutError:
        return
    raise AssertionError("missing timeout")


def restart():
    template = setup().replace(r"\begin{document}","% 中文偏移\n"+r"\begin{document}")
    source = template.replace("@FORMULA@",FORMULA).encode()
    updated = template.replace("@FORMULA@","x_i^2").encode()
    with process(source,"kill") as session:
        session.converge(request=False)
        result = session.edit(updated)
        assert result["routed"]=="fast"
        preview,_ = session.preview(result)
        session.child.kill()
        session.child.wait(timeout=5)
        try:
            session.converge()
        except (BrokenPipeError,RuntimeError):
            pass
        else:
            raise AssertionError("returned a stale page")
    with process(updated,"restart") as fresh:
        final = fresh.converge(request=False)
        assert convert(preview)==convert(final)
    print("UTF-8 edit, changed preamble, killed child and fresh session passed",flush=True)
