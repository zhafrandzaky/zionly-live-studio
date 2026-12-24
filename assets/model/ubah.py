"""Mengubah model MediaPipe (.tflite) menjadi ONNX untuk Zionly.

Pakai: pip install tflite onnx numpy && python ubah.py masuk.tflite keluar.onnx

Hanya operasi yang dipakai model di folder ini yang dikenali. Operasi lain
menghentikan skrip supaya model yang salah tidak lolos diam-diam.
Susunan data diubah dari NHWC ke NCHW dan bobot float16 dijadikan float32.
"""

import struct
import sys

import numpy as np
import onnx
import tflite
from onnx import TensorProto, helper, numpy_helper

source, target = sys.argv[1:3]
model = tflite.Model.GetRootAsModel(open(source, "rb").read(), 0)
graph = model.Subgraphs(0)
DTYPE = {0: np.float32, 1: np.float16, 2: np.int32}

const, name, nodes, inits = {}, {}, [], []


def shape(i):
    return [int(x) for x in graph.Tensors(i).ShapeAsNumpy()]


def options(op, kind):
    o = kind()
    raw = op.BuiltinOptions()
    o.Init(raw.Bytes, raw.Pos)
    return o


def init(label, value):
    inits.append(numpy_helper.from_array(np.ascontiguousarray(value), label))
    return label


def nchw(i):
    """Nama tensor untuk masukan ADD atau MUL, dengan konstanta yang sudah dibalik susunannya."""
    if i not in const:
        return name[i]
    v = const[i].astype(np.float32)
    v = v.reshape((1,) * (4 - v.ndim) + v.shape).transpose(0, 3, 1, 2)
    return init(f"c{i}", v)


def emit(kind, inputs, out, activation=0, **attrs):
    label = f"t{out}"
    name[out] = label
    if activation == 0:
        nodes.append(helper.make_node(kind, inputs, [label], **attrs))
        return
    nodes.append(helper.make_node(kind, inputs, [label + "a"], **attrs))
    if activation == 1:
        nodes.append(helper.make_node("Relu", [label + "a"], [label]))
    elif activation == 3:
        lo, hi = init(label + "lo", np.float32(0)), init(label + "hi", np.float32(6))
        nodes.append(helper.make_node("Clip", [label + "a", lo, hi], [label]))
    else:
        sys.exit(f"aktivasi {activation} belum dikenali")


def same(size, out, kernel, stride):
    total = max((out - 1) * stride + kernel - size, 0)
    return total // 2, total - total // 2


def pads(src, dst, kh, kw, sh, sw, valid):
    if valid:
        return [0, 0, 0, 0]
    top, bottom = same(shape(src)[1], shape(dst)[1], kh, sh)
    left, right = same(shape(src)[2], shape(dst)[2], kw, sw)
    return [top, left, bottom, right]


for i in range(graph.TensorsLength()):
    t = graph.Tensors(i)
    raw = model.Buffers(t.Buffer()).DataAsNumpy()
    if not isinstance(raw, int) and raw.size:
        const[i] = np.frombuffer(raw.tobytes(), DTYPE[t.Type()]).reshape(shape(i))

entry = graph.Inputs(0)
results = [int(i) for i in graph.OutputsAsNumpy()]
name[entry] = "gambar"

for n in range(graph.OperatorsLength()):
    op = graph.Operators(n)
    code = model.OperatorCodes(op.OpcodeIndex())
    kind = tflite.opcode2name(max(code.BuiltinCode(), code.DeprecatedBuiltinCode()))
    a = [int(x) for x in op.InputsAsNumpy()]
    out = int(op.OutputsAsNumpy()[0])
    if kind == "DEQUANTIZE":
        const[out] = const[a[0]].astype(np.float32)
    elif kind in ("CONV_2D", "DEPTHWISE_CONV_2D"):
        deep = kind == "DEPTHWISE_CONV_2D"
        o = options(op, tflite.DepthwiseConv2DOptions if deep else tflite.Conv2DOptions)
        w = const[a[1]]
        w = w.transpose(3, 0, 1, 2) if deep else w.transpose(0, 3, 1, 2)
        kh, kw = w.shape[2:]
        s = [o.StrideH(), o.StrideW()]
        assert o.DilationHFactor() == o.DilationWFactor() == 1
        emit(
            "Conv",
            [name[a[0]], init(f"w{n}", w), init(f"b{n}", const[a[2]])],
            out,
            o.FusedActivationFunction(),
            kernel_shape=[kh, kw],
            strides=s,
            pads=pads(a[0], out, kh, kw, *s, o.Padding() == 1),
            group=w.shape[0] if deep else 1,
        )
    elif kind in ("ADD", "MUL"):
        o = options(op, tflite.AddOptions if kind == "ADD" else tflite.MulOptions)
        emit(kind.capitalize(), [nchw(a[0]), nchw(a[1])], out, o.FusedActivationFunction())
    elif kind == "RELU":
        emit("Relu", [name[a[0]]], out)
    elif kind == "LOGISTIC":
        emit("Sigmoid", [name[a[0]]], out)
    elif kind == "HARD_SWISH":
        emit("HardSwish", [name[a[0]]], out)
    elif kind == "MEAN":
        assert sorted(const[a[1]].ravel().tolist()) == [1, 2]
        emit("GlobalAveragePool", [name[a[0]]], out)
    elif kind == "AVERAGE_POOL_2D":
        o = options(op, tflite.Pool2DOptions)
        assert [o.FilterHeight(), o.FilterWidth()] == shape(a[0])[1:3] and shape(out)[1:3] == [1, 1]
        emit("GlobalAveragePool", [name[a[0]]], out)
    elif kind == "RESIZE_BILINEAR":
        o = options(op, tflite.ResizeBilinearOptions)
        mode = "align_corners" if o.AlignCorners() else "half_pixel" if o.HalfPixelCenters() else "asymmetric"
        h, w = shape(out)[1:3]
        size = init(f"s{n}", np.array([1, shape(out)[3], h, w], np.int64))
        emit("Resize", [name[a[0]], "", "", size], out, mode="linear", coordinate_transformation_mode=mode)
    elif kind == "PRELU":
        slope = const[a[1]].astype(np.float32).transpose(2, 0, 1)
        emit("PRelu", [name[a[0]], init(f"p{n}", slope)], out)
    elif kind == "MAX_POOL_2D":
        o = options(op, tflite.Pool2DOptions)
        k, s = [o.FilterHeight(), o.FilterWidth()], [o.StrideH(), o.StrideW()]
        emit("MaxPool", [name[a[0]]], out, kernel_shape=k, strides=s, pads=pads(a[0], out, *k, *s, o.Padding() == 1))
    elif kind == "PAD":
        b, h, w, c = const[a[1]].astype(np.int64).reshape(4, 2)
        emit("Pad", [name[a[0]], init(f"p{n}", np.array([v[side] for side in (0, 1) for v in (b, c, h, w)]))], out)
    elif kind == "RESHAPE":
        # Susunan aslinya kanal di belakang, jadi dibalik dulu sebelum diratakan.
        nodes.append(helper.make_node("Transpose", [name[a[0]]], [f"r{n}"], perm=[0, 2, 3, 1]))
        emit("Reshape", [f"r{n}", init(f"s{n}", np.array(shape(out), np.int64))], out)
    elif kind == "CONCATENATION":
        o = options(op, tflite.ConcatenationOptions)
        assert len(shape(out)) == 3
        emit("Concat", [name[i] for i in a], out, o.FusedActivationFunction(), axis=o.Axis())
    elif kind == "CUSTOM" and code.CustomCode() == b"Convolution2DTransposeBias":
        padding, sw, sh = struct.unpack("<3i", op.CustomOptionsAsNumpy().tobytes()[:12])
        w = const[a[1]].transpose(3, 0, 1, 2)
        kh, kw = w.shape[2:]
        p = []
        for size, dst, k, s in zip(shape(a[0])[1:3], shape(out)[1:3], (kh, kw), (sh, sw)):
            total = (size - 1) * s + k - dst
            p.append((total // 2, total - total // 2))
        emit(
            "ConvTranspose",
            [name[a[0]], init(f"w{n}", w), init(f"b{n}", const[a[2]])],
            out,
            kernel_shape=[kh, kw],
            strides=[sh, sw],
            pads=[p[0][0], p[1][0], p[0][1], p[1][1]],
        )
    else:
        sys.exit(f"operasi {kind} belum dikenali")


def info(label, i):
    dims = shape(i)
    if len(dims) == 4:
        dims = [dims[0], dims[3], dims[1], dims[2]]
    return helper.make_tensor_value_info(label, TensorProto.FLOAT, dims)


g = helper.make_graph(nodes, "zionly", [info("gambar", entry)], [info(name[i], i) for i in results], inits)
m = helper.make_model(g, opset_imports=[helper.make_opsetid("", 14)], ir_version=8)
onnx.checker.check_model(m)
onnx.save(m, target)
