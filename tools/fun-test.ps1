# 2回目の Fun Test を1人ぶん始める。手順は docs/m5.md。
#   ./tools/fun-test.ps1 -Player 1
param(
    [Parameter(Mandatory)][ValidateRange(1, 5)][int]$Player,
    [string]$Game = "$PSScriptRoot/../local/M4",
    [string]$Study = "$PSScriptRoot/../local/study-m5",
    # 同じ人の試遊を、落ちたあとなどに続ける。
    [switch]$Continue,
    # ゲームに足す引数。動作の確認用。
    [string[]]$More = @()
)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path (Join-Path $Game 'PARADOX RALLY 88.exe')).Path
foreach ($name in 'car-2', 'era-1980', 'era-ancient', 'buddy-default') {
    foreach ($part in "$name.pak", "$name-hi.pak") {
        if (!(Test-Path (Join-Path $Game "assets/$part"))) { throw "assets/$part がありません" }
    }
}
foreach ($name in 'song-eighties.pak', 'song-ancient.pak', 'companion.pak') {
    if (!(Test-Path (Join-Path $Game "assets/$name"))) { throw "assets/$name がありません。曲と声なしでは試せません" }
}
$home1 = Join-Path $Study $Player
if ((Test-Path $home1) -and !$Continue) {
    throw "$Player 番はもう使っています。同じ人の続きなら -Continue を付けます。別の人には次の番号を使います"
}
New-Item -ItemType Directory -Force (Join-Path $home1 'reports'), (Join-Path $home1 'records') | Out-Null
$home1 = (Resolve-Path $home1).Path
$notes = Join-Path $home1 'notes.json'
if (!(Test-Path $notes)) {
    [ordered]@{
        laughed_after_link = $null; reacted_to_lean = $null; replayed_unasked = $null
        explained_difference = $null; unintended_smashes = $null; memo = ''
    } | ConvertTo-Json | Set-Content -Encoding utf8 $notes
}
$before = $env:PR88_SAVE_DIR, $env:PR88_REPORT_DIR
try {
    $env:PR88_SAVE_DIR = Join-Path $home1 'records'
    $env:PR88_REPORT_DIR = Join-Path $home1 'reports'
    $options = @('--measure', 'm1', '--width', '1920', '--height', '1080') + $More
    Start-Process -FilePath $exe -ArgumentList $options -WorkingDirectory (Split-Path $exe) -Wait
}
finally {
    $env:PR88_SAVE_DIR, $env:PR88_REPORT_DIR = $before
}
$count = @(Get-ChildItem (Join-Path $home1 'reports') -Filter 'm1-*.json').Count
Write-Host "$Player 番: 記録 $count レース。観察を書く所 $notes"
if (!$count) { Write-Warning '記録がありません。窓を閉じる前に、完走するか Esc → Q を押してください' }