#ifndef _USE_MATH_DEFINES
#define _USE_MATH_DEFINES
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif

#include <cmath>
#include <cstdint>
#include <new>

#include "signalsmith-stretch.h"

struct SignalsmithStretchHandle {
    signalsmith::stretch::SignalsmithStretch<float> stretch;
};

extern "C" {

SignalsmithStretchHandle* ss_create() {
    return new (std::nothrow) SignalsmithStretchHandle();
}

void ss_destroy(SignalsmithStretchHandle* h) {
    delete h;
}

void ss_configure(
    SignalsmithStretchHandle* h,
    int32_t channels,
    int32_t block_samples,
    int32_t interval_samples,
    int32_t split_computation
) {
    if (!h) return;
    h->stretch.configure(channels, block_samples, interval_samples, split_computation != 0);
}

void ss_preset_default(
    SignalsmithStretchHandle* h,
    int32_t channels,
    float sample_rate
) {
    if (!h) return;
    h->stretch.presetDefault(channels, sample_rate, false);
}

void ss_preset_cheaper(
    SignalsmithStretchHandle* h,
    int32_t channels,
    float sample_rate
) {
    if (!h) return;
    h->stretch.presetCheaper(channels, sample_rate, true);
}

void ss_reset(SignalsmithStretchHandle* h) {
    if (!h) return;
    h->stretch.reset();
}

void ss_set_transpose_semitones(
    SignalsmithStretchHandle* h,
    float semitones,
    float tonality_limit
) {
    if (!h) return;
    h->stretch.setTransposeSemitones(semitones, tonality_limit);
}

void ss_set_formant_semitones(
    SignalsmithStretchHandle* h,
    float semitones,
    int32_t compensate_pitch
) {
    if (!h) return;
    h->stretch.setFormantSemitones(semitones, compensate_pitch != 0);
}

void ss_set_formant_base(
    SignalsmithStretchHandle* h,
    float normalized_freq
) {
    if (!h) return;
    h->stretch.setFormantBase(normalized_freq);
}

int32_t ss_input_latency(const SignalsmithStretchHandle* h) {
    if (!h) return 0;
    return h->stretch.inputLatency();
}

int32_t ss_output_latency(const SignalsmithStretchHandle* h) {
    if (!h) return 0;
    return h->stretch.outputLatency();
}

void ss_process_mono(
    SignalsmithStretchHandle* h,
    const float* input,
    int32_t input_len,
    float* output,
    int32_t output_len
) {
    if (!h || !input || !output || input_len <= 0 || output_len <= 0) return;
    const float* in_ptrs[1] = { input };
    float* out_ptrs[1] = { output };
    h->stretch.process(in_ptrs, input_len, out_ptrs, output_len);
}

} // extern "C"
