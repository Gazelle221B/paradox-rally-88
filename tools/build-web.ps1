#requires -Version 7
# Web 用の wasm を作り、dist/ を組み立てる。
#   -Public    公開用。feature「dev」を入れない
#   -RustOnly  web/pkg/ まで作り、dist/ は組み立てない
param([switch]$Public, [switch]$RustOnly)
$ErrorActionPreference = 'Stop'
$toolchain = 'nightly-2026-03-05'
$oldFlags = $env:RUSTFLAGS
$oldTarget = $env:CARGO_TARGET_DIR
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    if ((Get-Content Cargo.lock -Raw) -notmatch 'name = "wasm-bindgen"\r?\nversion = "([^"]+)"') { throw 'Cargo.lock に wasm-bindgen が無い' }
    $wanted = $Matches[1]
    if (!(Get-Command wasm-bindgen -ErrorAction Ignore)) { throw "wasm-bindgen の CLI が無い。$wanted を入れる" }
    $found = (wasm-bindgen --version) -replace '^wasm-bindgen '
    if ($found -ne $wanted) { throw "wasm-bindgen の CLI は $found、Cargo.lock は $wanted。CLI を $wanted にそろえる" }

    # Windows 版とは設定が違うので、出力先を分ける。同じにすると、毎回作り直しになる。
    $target = $env:CARGO_TARGET_DIR ? $env:CARGO_TARGET_DIR : (Join-Path $PWD 'target')
    $env:CARGO_TARGET_DIR = Join-Path (Split-Path -Parent $target) 'web-target'
    $env:RUSTFLAGS = @(
        '-C target-feature=+atomics,+bulk-memory,+mutable-globals,+simd128'
        '-C link-arg=--shared-memory -C link-arg=--max-memory=2147483648 -C link-arg=--import-memory'
        '-C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size'
        '-C link-arg=--export=__tls_align -C link-arg=--export=__tls_base'
    ) -join ' '
    $features = $Public ? @() : @('--features', 'dev')
    cargo "+$toolchain" build --locked --lib --profile web --target wasm32-unknown-unknown -Z build-std=std,panic_abort @features
    if ($LASTEXITCODE) { throw 'wasm のビルドに失敗した' }
    wasm-bindgen --target web --out-dir web/pkg --no-typescript (Join-Path $env:CARGO_TARGET_DIR 'wasm32-unknown-unknown/web/pr88.wasm')
    if ($LASTEXITCODE) { throw 'wasm-bindgen に失敗した' }
    if (!$RustOnly) {
        if ($Public) { npm.cmd run build -- --public }
        else { npm.cmd run build }
        if ($LASTEXITCODE) { throw 'dist/ の組み立てに失敗した' }
        node tools/notices.mjs dist/notices.txt
        if ($LASTEXITCODE) { throw 'ライセンスの一覧を作れなかった' }
    }
} finally {
    $env:RUSTFLAGS = $oldFlags
    $env:CARGO_TARGET_DIR = $oldTarget
    Pop-Location
}
