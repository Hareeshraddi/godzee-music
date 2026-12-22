# Builds Godzee Music for Android (arm64-v8a) and packages a signed APK.
# Requires: JDK 17, Android SDK (platform 35, build-tools 35, NDK r27), rust target aarch64-linux-android.
param(
    [string]$Jdk = 'C:\Users\rocky\android-tools\jdk-17.0.21.1+2',
    [string]$Sdk = 'C:\Users\rocky\android-tools\sdk',
    [string]$Ndk = "$Sdk\ndk\27.3.13750724",
    [string]$Out = "$PSScriptRoot\..\dist\godzee-music-1.5.3-arm64.apk"
)

$ErrorActionPreference = 'Stop'
$repo = Resolve-Path "$PSScriptRoot\.."
$bt = "$Sdk\build-tools\35.0.1"
$tc = "$Ndk\toolchains\llvm\prebuilt\windows-x86_64\bin"
$vs = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake'

$env:JAVA_HOME = $Jdk
$env:ANDROID_NDK_HOME = $Ndk
$env:Path = "C:\Users\rocky\.cargo\bin;$tc;$Jdk\bin;$vs\CMake\bin;$vs\Ninja;$env:Path"
$env:CC_aarch64_linux_android = "$tc\aarch64-linux-android26-clang.cmd"
$env:CXX_aarch64_linux_android = "$tc\aarch64-linux-android26-clang++.cmd"
$env:AR_aarch64_linux_android = "$tc\llvm-ar.exe"
$env:RANLIB_aarch64_linux_android = "$tc\llvm-ranlib.exe"
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = "$tc\aarch64-linux-android26-clang.cmd"

Push-Location $repo
$work = Join-Path $env:TEMP 'godzee-android-apk'
New-Item -ItemType Directory -Force -Path $work | Out-Null

cargo build --release --target aarch64-linux-android --lib
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

& "$bt\aapt2.exe" compile --dir android\res -o "$work\res.zip"
if ($LASTEXITCODE -ne 0) { throw "aapt2 compile failed" }
& "$bt\aapt2.exe" link -o "$work\base.apk" -I "$Sdk\platforms\android-35\android.jar" --manifest android\AndroidManifest.xml "$work\res.zip" --min-sdk-version 26 --target-sdk-version 35
if ($LASTEXITCODE -ne 0) { throw "aapt2 link failed" }

Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::Open("$work\base.apk", 'Update')
try {
    [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
        $zip,
        "$repo\target\aarch64-linux-android\release\libgodzee_music.so",
        'lib/arm64-v8a/libgodzee_music.so',
        [System.IO.Compression.CompressionLevel]::NoCompression
    )
} finally { $zip.Dispose() }

& "$bt\zipalign.exe" -f -p 4 "$work\base.apk" "$work\aligned.apk"
if ($LASTEXITCODE -ne 0) { throw "zipalign failed" }
New-Item -ItemType Directory -Force -Path (Split-Path $Out) | Out-Null
& "$bt\apksigner.bat" sign --ks android\godzee.keystore --ks-pass pass:godzee123 --key-pass pass:godzee123 --ks-key-alias godzee --out $Out "$work\aligned.apk"
if ($LASTEXITCODE -ne 0) { throw "apksigner failed" }
& "$bt\apksigner.bat" verify --verbose $Out | Select-Object -First 4
Get-Item $Out | Select-Object FullName, Length
Pop-Location
