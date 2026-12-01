"""RMVPE's network to ncnn through pnnx (TorchScript traced at 320 frames, a second shape so the frame axis stays free),
then a check against PyTorch on the saved mel. Run from the output folder.
    export_rmvpe_ncnn.py WEIGHTS.pt MEL.npy SALIENCE.npy"""
import sys, time
import numpy as np, torch
_ext = __import__('os').environ.get('PE_EXTERNAL', 'external')  # the folder with rvc_stub/ and rvc_rmvpe.py
sys.path[:0] = [_ext + '/rvc_stub', _ext]
from rvc_rmvpe import E2E
import pnnx
w, melp, refp = sys.argv[1:4]
model = E2E(4, 1, (2, 2)); model.load_state_dict(torch.load(w, map_location='cpu')); model = model.float().eval()
pnnx.export(model, 'rmvpe.pt', (torch.rand(1, 128, 320),), (torch.rand(1, 128, 640),))
import ncnn
mel, ref = np.load(melp), np.load(refp)
net = ncnn.Net(); net.opt.use_vulkan_compute = False
for threads in (1, 4, 8):
    net = ncnn.Net(); net.opt.use_vulkan_compute = False; net.opt.num_threads = threads
    net.load_param('rmvpe.ncnn.param'); net.load_model('rmvpe.ncnn.bin')
    t = time.time()
    ex = net.create_extractor(); ex.input('in0', ncnn.Mat(mel[0].copy())); _, out = ex.extract('out0')
    got = np.array(out)
    print('ncnn threads', threads, round(time.time() - t, 2), 's shape', got.shape, 'max diff', float(np.abs(got.reshape(ref.shape) - ref).max()),
          'argmax same', float((got.reshape(ref.shape).argmax(-1) == ref.argmax(-1)).mean()))
