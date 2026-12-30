# Run only tagged product code. No signing credentials or repository write access.
$ErrorActionPreference = 'Stop'
$candidate = (Resolve-Path -LiteralPath 'device-library').Path
$releases = gh api --paginate --slurp 'repos/BigTiger12688/BatteryHub/releases?per_page=100' | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Cannot enumerate application releases' }
$tags = @($releases | ForEach-Object { $_ } | ForEach-Object { $_ } |
    Where-Object { -not $_.draft -and -not $_.prerelease -and $_.tag_name -cmatch '^V[0-9]+\.[0-9]+\.[0-9]+$' } |
    Sort-Object published_at -Descending | Select-Object -First 2 -ExpandProperty tag_name)
if (!$tags.Count) { throw 'Missing app baselines' }
$work = Join-Path ([IO.Path]::GetTempPath()) ("batteryhub-engine-" + [guid]::NewGuid())
$repo = 'https://github.com/BigTiger12688/BatteryHub.git'
foreach ($tag in $tags) {
    $src = Join-Path $work $tag
    $listing = gh api "repos/BigTiger12688/BatteryHub/git/trees/$($tag)?recursive=1" | ConvertFrom-Json
    if ($listing.truncated) { throw "Truncated tree for $tag" }
    $gate = $listing.tree | Where-Object path -eq 'examples/library_gate.rs'
    if ($LASTEXITCODE) { throw "Cannot read $tag" }
    if (!$gate) {
        Write-Output "$tag predates capability negotiation. Retain its frozen channel."
        continue
    }
    git clone --quiet --depth 1 --branch $tag --single-branch $repo $src
    if ($LASTEXITCODE) { throw "Cannot check out $tag" }
    Push-Location -LiteralPath $src
    try {
        # Force separate build resources for each actual historical binary.
        $out = Join-Path $src 'target'
        $lines = cargo run --quiet --locked --target-dir $out --example library_gate -- $candidate
        if ($LASTEXITCODE) { throw "Broken compatibility with $tag" }
        $report = $lines | ConvertFrom-Json
        $issues = @($report.issues.PSObject.Properties | ForEach-Object { $_.Name })
        Write-Output "$tag effective=$($report.effective) total=$($report.total) deferred=$($issues.Count)"
        if ($env:GITHUB_STEP_SUMMARY) {
            "$tag · $($report.effective) effective · $($issues.Count) deferred" | Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY
            foreach ($id in $issues) { "- $id" | Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY }
        }
    } finally { Pop-Location }
}
