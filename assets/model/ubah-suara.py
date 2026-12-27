"""Menyatukan model Hush menjadi satu berkas ONNX yang berjalan 10 milidetik demi 10 milidetik.

Pakai: pip install onnx onnxruntime numpy && python ubah-suara.py folder-model keluar.onnx

Folder model berisi enc.onnx, erb_dec.onnx, dan df_dec.onnx. Aslinya ketiganya membaca
satu rekaman utuh. Di sini ingatannya (keadaan GRU dan dua potongan suara sebelumnya)
dijadikan masukan dan keluaran, supaya bisa dilanjutkan pada panggilan berikutnya.
Bobotnya tidak diubah.
"""

import os
import sys
import tempfile

import onnx
import onnxruntime
from onnx import TensorProto, compose, helper

folder, target = sys.argv[1:3]
PAST = 3  # Lapisan pertama melihat potongan sekarang dan dua potongan sebelumnya.


def part(name):
    m = onnx.load(os.path.join(folder, name + ".onnx"))
    g = m.graph
    drop, states = [], []
    for n in g.node:
        if n.op_type == "Pad":
            # Potongan sebelumnya datang dari masukan, jadi tidak perlu diganti nol.
            assert n.input[0] in ("feat_erb", "feat_spec")
            for other in g.node:
                other.input[:] = [n.input[0] if i == n.output[0] else i for i in other.input]
            drop.append(n)
        elif n.op_type == "GRU":
            before, after = f"{name}_{len(states)}_awal", f"{name}_{len(states)}_akhir"
            n.input[5] = before
            while len(n.output) < 2:
                n.output.append("")
            if n.output[1]:
                for other in g.node:
                    other.input[:] = [after if i == n.output[1] else i for i in other.input]
            n.output[1] = after
            states.append((before, after))
    for n in drop:
        g.node.remove(n)
    del g.value_info[:]
    for i in g.input:
        dims = i.type.tensor_type.shape.dim
        if i.name in ("feat_erb", "feat_spec"):
            dims[2].dim_value = PAST
        else:
            dims[1 if i.name == "emb" else 2].dim_value = 1
    for before, after in states:
        shape = [1, 1, 256]
        g.input.append(helper.make_tensor_value_info(before, TensorProto.FLOAT, shape))
        g.output.append(helper.make_tensor_value_info(after, TensorProto.FLOAT, shape))
    m.ir_version = 8
    return compose.add_prefix(m, name + "/", rename_inputs=False, rename_outputs=False)


def join(a, b, shared):
    # Keluaran yang dipakai bagian berikutnya tetap tersedia untuk bagian sesudahnya.
    kept = [o.name for o in a.graph.output] + [o.name for o in b.graph.output]
    return compose.merge_models(a, b, io_map=[(s, s) for s in shared], outputs=kept)


whole = join(part("enc"), part("erb_dec"), ["emb", "e0", "e1", "e2", "e3"])
whole = join(whole, part("df_dec"), ["emb", "c0"])
wanted = {"lsnr", "m", "coefs"} | {o.name for o in whole.graph.output if o.name.endswith("_akhir")}
results = [o for o in whole.graph.output if o.name in wanted]
del whole.graph.output[:]
whole.graph.output.extend(results)

# Ukurannya kini tetap, jadi semua perhitungan bentuk bisa diselesaikan di sini.
with tempfile.TemporaryDirectory() as tmp:
    raw = os.path.join(tmp, "mentah.onnx")
    onnx.save(whole, raw)
    o = onnxruntime.SessionOptions()
    o.graph_optimization_level = onnxruntime.GraphOptimizationLevel.ORT_ENABLE_BASIC
    o.optimized_model_filepath = os.path.join(tmp, "padat.onnx")
    onnxruntime.InferenceSession(raw, o, providers=["CPUExecutionProvider"])
    m = onnx.load(o.optimized_model_filepath)
m = helper.make_model(m.graph, opset_imports=[helper.make_opsetid("", 14)], ir_version=8)
onnx.checker.check_model(m)
onnx.save(m, target)
