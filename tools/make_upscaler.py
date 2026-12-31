"""assets/models/upscale-x4.onnx out of Real-ESRGAN's realesr-general-x4v3.pth (BSD-3-Clause, https://github.com/xinntao/Real-ESRGAN,
release v0.2.5.0): python make_upscaler.py <the .pth> <out.onnx>. Needs the package onnx, not torch. The numbers are kept in half precision."""
import pickle, sys, zipfile
import numpy as np, onnx
from onnx import TensorProto as T, helper as h, numpy_helper as nh

def weights(path):
    z = zipfile.ZipFile(path); root = z.namelist()[0].split("/")[0]
    class Kind:
        def __init__(s, t): s.t = t
    kinds = {"FloatStorage": np.float32, "HalfStorage": np.float16}
    class U(pickle.Unpickler):  # only what a table of tensors needs: a pickle could ask for anything
        def find_class(s, m, n):
            if n in kinds: return Kind(kinds[n])
            if (m, n) == ("torch._utils", "_rebuild_tensor_v2"): return lambda st, off, size, stride, *_: np.lib.stride_tricks.as_strided(st[off:], size, [x * st.itemsize for x in stride]).copy()
            if (m, n) == ("collections", "OrderedDict"): from collections import OrderedDict; return OrderedDict
            raise pickle.UnpicklingError(f"{m}.{n}")
        def persistent_load(s, p): return np.frombuffer(z.read(f"{root}/data/{p[2]}"), p[1].t)
    d = U(z.open(f"{root}/data.pkl")).load()
    return d.get("params_ema") or d["params"]

w = weights(sys.argv[1]); last = max(int(k.split(".")[1]) for k in w)
nodes, inits, x = [], [], "x"
def const(name, a):
    inits.append(nh.from_array(np.ascontiguousarray(a, np.float16), name + "_h")); nodes.append(h.make_node("Cast", [name + "_h"], [name], to=T.FLOAT)); return name
for i in range(last + 1):
    a, o = w.get(f"body.{i}.weight"), f"y{i}"
    if a.ndim == 4: nodes.append(h.make_node("Conv", [x, const(f"w{i}", a), const(f"b{i}", w[f"body.{i}.bias"])], [o], kernel_shape=[3, 3], pads=[1, 1, 1, 1]))
    else: nodes.append(h.make_node("PRelu", [x, const(f"s{i}", a.reshape(-1, 1, 1))], [o]))
    x = o
nodes.append(h.make_node("DepthToSpace", [x], ["d"], blocksize=4, mode="CRD"))
inits += [nh.from_array(np.array([], np.float32), "roi"), nh.from_array(np.array([1, 1, 4, 4], np.float32), "four")]
nodes += [h.make_node("Resize", ["x", "roi", "four"], ["n"], mode="nearest", coordinate_transformation_mode="asymmetric", nearest_mode="floor"), h.make_node("Add", ["d", "n"], ["y"])]
g = h.make_graph(nodes, "upscale", [h.make_tensor_value_info("x", T.FLOAT, [1, 3, "h", "w"])], [h.make_tensor_value_info("y", T.FLOAT, [1, 3, "h4", "w4"])], inits)
m = h.make_model(g, opset_imports=[h.make_opsetid("", 11)], ir_version=6, producer_name="make_upscaler.py"); onnx.checker.check_model(m); onnx.save(m, sys.argv[2])
print("layers", last + 1, "bytes", len(m.SerializeToString()))
