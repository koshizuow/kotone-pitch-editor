"""RMVPE's network (RVC's MIT weights; the U-Net and the GRU, not the mel front end or the decoding) to ONNX, and a
check of the export against PyTorch on a real take's mel.
    export_rmvpe.py WEIGHTS.pt OUT.onnx TAKE.wav
Input: log mel (1, 128, T) with T a multiple of 32; output: salience (1, T, 360)."""
import sys
import numpy as np, torch, soundfile, librosa
_ext = __import__('os').environ.get('PE_EXTERNAL', 'external')  # the folder with rvc_stub/ and rvc_rmvpe.py
sys.path[:0] = [_ext + '/rvc_stub', _ext]
from rvc_rmvpe import E2E, MelSpectrogram

w, out, take = sys.argv[1:4]
model = E2E(4, 1, (2, 2)); model.load_state_dict(torch.load(w, map_location='cpu')); model.eval()
dummy = torch.zeros(1, 128, 320)
torch.onnx.export(model, dummy, out, input_names=['mel'], output_names=['salience'], opset_version=17,
                  dynamic_axes={'mel': {2: 'frames'}, 'salience': {1: 'frames'}}, dynamo=False)
x, r = soundfile.read(take, always_2d=True)
y = librosa.resample(x.mean(1)[int(60 * r):int(90 * r)], orig_sr=r, target_sr=16000).astype(np.float32)
mel = MelSpectrogram(False, 128, 16000, 1024, 160, None, 30, 8000)(torch.from_numpy(y)[None], center=True)
n = mel.shape[-1]; pad = 32 * ((n - 1) // 32 + 1) - n
mel = torch.nn.functional.pad(mel, (0, pad))
with torch.no_grad():
    ref = model(mel).numpy()
import onnxruntime as ort
s = ort.InferenceSession(out, providers=['CPUExecutionProvider'])
got = s.run(None, {'mel': mel.numpy()})[0]
np.save(out.replace('.onnx', '_check_mel.npy'), mel.numpy()); np.save(out.replace('.onnx', '_check_salience.npy'), ref)
print('frames', n, 'max |onnxruntime - torch|', float(np.abs(got - ref).max()), 'argmax same', float((got.argmax(-1) == ref.argmax(-1)).mean()))
