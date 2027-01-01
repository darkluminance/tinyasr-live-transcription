# Run from the repository root after checking out the pinned audio.cpp source.
$ErrorActionPreference = "Stop"
if (!(Test-Path "audio.cpp/CMakeLists.txt")) {
    throw "Clone audio.cpp into the project root first. See README.md."
}
$patch = (Resolve-Path "scripts/tinyasr-hotwords.patch").Path
git -C audio.cpp apply --reverse --check "$patch" 2>$null
if ($LASTEXITCODE) {
    git -C audio.cpp apply "$patch"
    if ($LASTEXITCODE) { throw "Cannot apply hotword patch. Check the audio.cpp revision." }
}
cmake -S audio.cpp -B dist/engine -G "Visual Studio 17 2022" -A x64 `
    -DAUDIOCPP_MODEL_SET=custom `
    -DAUDIOCPP_MODELS=tinyasr `
    -DAUDIOCPP_DEPLOYMENT_BUILD=ON `
    -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded `
    -DENGINE_ENABLE_OPENMP=OFF `
    -DGGML_OPENMP=OFF `
    -DENGINE_ENABLE_NATIVE_CPU=OFF `
    -DGGML_NATIVE=OFF `
    -DGGML_AVX2=ON `
    -DGGML_AVX=ON `
    -DGGML_FMA=ON `
    -DGGML_F16C=ON `
    "-DCMAKE_CXX_FLAGS=/MP4 /EHsc"
if ($LASTEXITCODE) { throw "CMake configure failed" }
cmake --build dist/engine --config Release --target audiocpp_cli --parallel 3
if ($LASTEXITCODE) { throw "CMake build failed" }
Copy-Item dist/engine/bin/Release/audiocpp_cli.exe runtime/audiocpp_cli.exe -Force
