# Run from the repository root after scripts/build-engine.ps1.
$ErrorActionPreference = "Stop"
if (!(Test-Path "dist/engine/Release/engine_runtime.lib")) {
    throw "Build the audio.cpp runtime with scripts/build-engine.ps1 first."
}
if ($env:VSCMD_ARG_TGT_ARCH -ne "x64") {
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (!$vs) { throw "Install Visual Studio Build Tools with Desktop development with C++." }
    & "$vs\Common7\Tools\Launch-VsDevShell.ps1" -Arch amd64 -HostArch amd64 -SkipAutomaticLocation
}
cl.exe /nologo /std:c++17 /O2 /MT /EHsc /DNDEBUG /DGGML_USE_CPU `
    /Iaudio.cpp/include /Iaudio.cpp/external/ggml/include /Idist/engine/generated `
    /Fodist/worker.obj /Feruntime/soundline-worker.exe scripts/worker.cpp `
    /link /LIBPATH:dist/engine/Release /LIBPATH:dist/engine/ggml/src/Release `
    /LIBPATH:dist/engine/external/sentencepiece/src/Release `
    engine_runtime.lib ggml.lib ggml-cpu.lib ggml-base.lib sentencepiece.lib `
    cjson_vendor.lib yaml_vendor.lib advapi32.lib
if ($LASTEXITCODE) { throw "Worker compilation failed" }
