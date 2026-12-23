"""Resolve the graphics state at actual stroke operators, including nested Forms."""

from text_audit.pdf_objects import Document, operators


def strokes(doc, stack, resources, stream, inherited):
    states = [inherited.copy()]
    path = []
    for op, args in operators(stream):
        state = states[-1]
        if op == "q":
            states.append(state.copy())
        elif op == "Q":
            assert len(states) > 1
            states.pop()
        elif op == "gs":
            ref = doc.lookup(stack, resources, "/ExtGState", args[0])
            state.update(doc.resolve(ref))
        elif op == "Do":
            ref = doc.lookup(stack, resources, "/XObject", args[0])
            obj = doc.resolve(ref)
            if obj["/Subtype"] == "/Form":
                assert ref not in stack
                local = doc.resolve(obj.get("/Resources", resources))
                yield from strokes(doc, stack + [ref], local, doc.stream(ref), state)
        elif op in ("w", "M", "J", "j"):
            state[op] = float(args[0])
        elif op in ("m", "l", "c", "h", "re"):
            path.append((op, list(map(float, args))))
        elif op in ("S", "s", "B", "B*", "b", "b*", "n", "f", "f*"):
            if op not in ("n", "f", "f*"):
                yield dict(state, path=path, operator=op)
            path = []
    assert len(states) == 1


def read(path):
    doc = Document(path)
    for page in doc.pages:
        resources = doc.page_resources(page["object"])
        stream = b"\n".join(doc.stream(ref) for ref in page["contents"])
        yield from strokes(doc, [page["object"]], resources, stream, {"/ca": 1, "/CA": 1})


def triangles(path, join):
    pens = [s for s in read(path) if s.get("w") == 1.35]
    assert len(pens) == 3
    for pen in pens:
        assert pen["operator"] == "B" and pen["path"][-1][0] == "h"
        if join == 0:
            assert pen["M"] == 20
        assert pen["j"] == join and (pen["/ca"], pen["/CA"]) == (0.1, 1), pen
    return [s["path"] for s in pens]
