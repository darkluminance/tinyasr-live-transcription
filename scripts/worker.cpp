// A single TinyASR session serves independent 16 kHz mono PCM16 clips.
// stdin/stdout are little-endian u32 byte lengths followed by PCM/UTF-8.
// EOF between requests ends the process. Fail closed on malformed input.
#include "engine/framework/runtime/registry.h"

#include <cstdint>
#include <cstdio>
#include <exception>
#include <fcntl.h>
#include <io.h>
#include <vector>

namespace rt = engine::runtime;

int wmain(int argc, wchar_t **argv) try {
    if (argc != 2 || _setmode(_fileno(stdin), _O_BINARY) < 0 ||
        _setmode(_fileno(stdout), _O_BINARY) < 0) return 1;

    rt::ModelLoadRequest load;
    load.model_path = argv[1];
    load.family_hint = "tinyasr";
    const auto model = rt::make_default_registry().load(load);
    rt::SessionOptions options;
    options.backend.type = engine::core::BackendType::Cpu;
    options.backend.threads = 4;
    auto session = model->create_task_session({rt::VoiceTaskKind::Asr, rt::RunMode::Offline}, options);
    auto &asr = dynamic_cast<rt::IOfflineVoiceTaskSession &>(*session);
    rt::TaskRequest request;
    request.options["language"] = "en";
    request.audio_input = rt::AudioBuffer{16000, 1, {}};
    session->prepare({});
    std::vector<int16_t> pcm;
    auto &samples = request.audio_input->samples;
    for (;;) {
        uint32_t bytes = 0;
        const auto n = std::fread(&bytes, 1, sizeof(bytes), stdin);
        if (n == 0 && std::feof(stdin)) return 0;
        if (n != sizeof(bytes) || !bytes || bytes % 2 || bytes > 32000 * 60) return 2;
        pcm.resize(bytes / sizeof(int16_t));
        if (std::fread(pcm.data(), 1, bytes, stdin) != bytes) return 2;
        samples.resize(pcm.size());
        for (size_t i = 0; i < pcm.size(); ++i) samples[i] = pcm[i] / 32768.0f;

        const auto result = asr.run(request);
        const auto text = result.text_output ? result.text_output->text : std::string{};
        bytes = static_cast<uint32_t>(text.size());
        if (std::fwrite(&bytes, sizeof(bytes), 1, stdout) != 1 ||
            std::fwrite(text.data(), 1, bytes, stdout) != bytes ||
            std::fflush(stdout) != 0) return 3;
    }
} catch (const std::exception &error) {
    std::fprintf(stderr, "TinyASR worker: %s\n", error.what());
    return 4;
}
