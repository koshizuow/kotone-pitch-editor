// The network through ncnn: a net loaded once, run on a (128 x frames) log mel, the (frames x 360) salience copied out.
// CPU only here (the GPU needs full-precision storage and chunking: measured 2026-12-01, half storage was 21 cents off).
#include "net.h"
#include <cstring>

extern "C" {

void* pe_net_load(const char* param, const char* bin, int threads) {
    ncnn::Net* net = new ncnn::Net;
    net->opt.use_vulkan_compute = false;
    net->opt.num_threads = threads;
    if (net->load_param(param) != 0 || net->load_model(bin) != 0) {
        delete net;
        return nullptr;
    }
    return net;
}

// mel: 128 rows of `frames` values; out: frames rows of 360. Returns 0 when it worked.
int pe_net_run(void* handle, const float* mel, int frames, float* out) {
    ncnn::Net* net = static_cast<ncnn::Net*>(handle);
    ncnn::Mat in(frames, 128);
    for (int y = 0; y < 128; y++) std::memcpy(in.row(y), mel + (size_t)y * frames, sizeof(float) * frames);
    ncnn::Extractor ex = net->create_extractor();
    if (ex.input("in0", in) != 0) return 1;
    ncnn::Mat o;
    if (ex.extract("out0", o) != 0) return 2;
    if (o.w != 360 || o.h != frames) return 3;
    for (int y = 0; y < frames; y++) std::memcpy(out + (size_t)y * 360, o.row(y), sizeof(float) * 360);
    return 0;
}

void pe_net_free(void* handle) { delete static_cast<ncnn::Net*>(handle); }
}
